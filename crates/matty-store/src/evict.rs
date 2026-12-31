//! Keeping the cache under its size cap (PLAN §6.5).
//!
//! The cap is shared. Posts may fill what media leaves free, but once the
//! cache is over the cap they are cut back to half of it first: history is
//! trimmed to the newest posts of each channel, channels viewed longest
//! ago first. Media gives up the rest, least recently used first. So media
//! always has half the cap, however many posts there are (#2736). Drafts
//! and the outbox are never touched, nor are the channels the caller
//! protects (the open one), followed thread roots, or posts still waiting
//! in the outbox.

use rusqlite::{Connection, OptionalExtension as _, params};

use crate::Result;
use crate::media::MediaCache;

/// Posts kept per channel when history is trimmed.
pub const KEEP_POSTS_PER_CHANNEL: usize = 200;

/// What one eviction pass did.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Evicted {
    /// Media entries dropped.
    pub media: usize,
    /// Media files that would not delete; a later pass tries them again.
    pub stuck: usize,
    /// Posts dropped.
    pub posts: usize,
    /// Cache size after, in bytes.
    pub bytes_after: i64,
}

/// Bytes the cache uses: the database's used pages plus the media files.
pub fn usage(conn: &Connection, media: &MediaCache) -> Result<i64> {
    let files = media.dir().map_or(Ok(0), |_| media.total_size(conn))?;
    Ok(database_bytes(conn)? + files)
}

fn database_bytes(conn: &Connection) -> Result<i64> {
    let pages: i64 = conn.query_row("PRAGMA page_count", [], |row| row.get(0))?;
    let free: i64 = conn.query_row("PRAGMA freelist_count", [], |row| row.get(0))?;
    let size: i64 = conn.query_row("PRAGMA page_size", [], |row| row.get(0))?;
    Ok((pages - free) * size)
}

/// Drops cached data until the cache uses at most `cap_bytes`, or nothing
/// more may go. Run it on the sync thread after large writes and on a timer.
///
/// Posts go first when they hold more than half the cap, down to that
/// half: each channel but those in `keep`, such as the open one, may be
/// trimmed to its newest `posts_per_channel`. Then media goes, least
/// recently used first. Were media to go first, a cache whose posts alone
/// reach the cap would drop every picture at every pass.
///
/// Where media is kept in the database itself, as in the browser, its
/// pages cannot be told from those of posts. There media goes first and
/// posts after, as it always did. Trimming runs in one transaction; the
/// caller must not hold one.
pub fn evict_to(
    conn: &Connection,
    media: &MediaCache,
    cap_bytes: i64,
    keep: &[&str],
    posts_per_channel: usize,
) -> Result<Evicted> {
    let bytes_before = usage(conn, media)?;
    let mut evicted = Evicted {
        bytes_after: bytes_before,
        ..Evicted::default()
    };
    if bytes_before <= cap_bytes {
        return Ok(evicted);
    }

    let posts_share = cap_bytes / 2;
    if media.dir().is_some() && database_bytes(conn)? > posts_share {
        evicted.posts = trim_history(conn, keep, posts_per_channel, || {
            Ok(database_bytes(conn)? <= posts_share)
        })?;
    }

    let mut used = usage(conn, media)?;
    let entries = media.least_recent(conn)?;
    let mut rest = entries.iter();
    // A file that will not delete frees nothing: others go in its place, or
    // one such file would keep the cache over its limit for good.
    while used > cap_bytes && !rest.as_slice().is_empty() {
        let mut to_remove = Vec::new();
        while used > cap_bytes
            && let Some((key, size)) = rest.next()
        {
            used -= size;
            to_remove.push(key.clone());
        }
        evicted.media += to_remove.len();
        match media.remove_batch(conn, &to_remove) {
            Ok(()) => {}
            Err(crate::StoreError::Io(_)) => {
                let left = media.least_recent(conn)?.len();
                // Another Matty may have added some since.
                evicted.stuck = left.saturating_sub(rest.len());
                evicted.media = entries.len().saturating_sub(left);
                used = usage(conn, media)?;
            }
            Err(error) => return Err(error),
        }
    }

    // Only where media is in the database: with files, posts over the cap
    // after their trim above have no more to give.
    if media.dir().is_none() && usage(conn, media)? > cap_bytes {
        evicted.posts = trim_history(conn, keep, posts_per_channel, || {
            Ok(usage(conn, media)? <= cap_bytes)
        })?;
    }
    evicted.bytes_after = usage(conn, media)?;
    Ok(evicted)
}

/// Trims channels to their newest posts, viewed longest ago first, until
/// `done` says the cap is met. Returns the number of posts dropped.
fn trim_history(
    conn: &Connection,
    keep: &[&str],
    posts_per_channel: usize,
    mut done: impl FnMut() -> Result<bool>,
) -> Result<usize> {
    let limit = i64::try_from(posts_per_channel).unwrap_or(i64::MAX);
    // Counting reads only the index. A channel's newest post carries the
    // time it was last viewed (`posts::touch_channel`) or last got a post,
    // so the order needs one row a channel, not `MAX(touched_at)` over
    // every cached post: 250 ms a pass on a 480,000-post cache, 30 ms so.
    let channels: Vec<String> = conn
        .prepare(
            "SELECT channel_id FROM
                 (SELECT channel_id FROM posts GROUP BY channel_id HAVING COUNT(*) > ?1) AS full
             ORDER BY (SELECT touched_at FROM posts WHERE channel_id = full.channel_id
                       ORDER BY create_at DESC LIMIT 1), channel_id",
        )?
        .query_map([limit], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    conn.execute_batch("BEGIN IMMEDIATE")?;
    let result = (|| -> Result<usize> {
        let mut removed = 0;
        for channel in channels {
            if keep.contains(&channel.as_str()) {
                continue;
            }
            removed += trim_channel(conn, &channel, limit)?;
            if done()? {
                break;
            }
        }
        Ok(removed)
    })();
    match result {
        Ok(removed) => {
            conn.execute_batch("COMMIT")?;
            Ok(removed)
        }
        Err(error) => {
            // On a full disk SQLite has rolled back by itself, and there is
            // nothing left to undo: the first error is the one to tell.
            let _ = conn.execute_batch("ROLLBACK");
            Err(error)
        }
    }
}

/// Drops a channel's posts older than its newest `limit`, except followed
/// thread roots and posts still in the outbox, with their files.
fn trim_channel(conn: &Connection, channel: &str, limit: i64) -> Result<usize> {
    // The oldest post that stays; everything before it may go.
    let Some((at, id)) = conn
        .prepare_cached(
            "SELECT create_at, id FROM posts WHERE channel_id = ?1
             ORDER BY create_at DESC, id DESC LIMIT 1 OFFSET ?2",
        )?
        .query_row(params![channel, limit - 1], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .optional()?
    else {
        return Ok(0);
    };
    let count = conn
        .prepare_cached(
            "DELETE FROM posts
             WHERE channel_id = ?1 AND (create_at, id) < (?2, ?3)
               AND id NOT IN (SELECT id FROM threads WHERE is_following = 1)
               AND id NOT IN (SELECT pending_post_id FROM outbox)",
        )?
        .execute(params![channel, at, id])?;
    conn.prepare_cached(
        "DELETE FROM files WHERE channel_id = ?1 AND post_id != ''
             AND post_id NOT IN (SELECT id FROM posts WHERE channel_id = ?1)",
    )?
    .execute([channel])?;
    Ok(count)
}
