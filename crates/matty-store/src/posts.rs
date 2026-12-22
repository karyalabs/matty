//! Posts, threads, reactions, files, drafts and sync cursors.
//!
//! Posts come back as [`Post`] with `metadata.reactions` and `metadata.files`
//! filled from their own tables, which are the source of truth once stored:
//! `reaction_added` and friends change the tables, not the post's JSON.

use std::collections::{HashMap, HashSet};

use matty_api::models::{Draft, FileInfo, Post, PostMetadata, Reaction, UserThread};
use rusqlite::{Connection, OptionalExtension as _, Row, params};

use crate::{Result, json};

/// The local clock in ms, for `touched_at`.
pub fn now_ms() -> i64 {
    web_time::SystemTime::now()
        .duration_since(web_time::UNIX_EPOCH)
        .map_or(0, |since| {
            i64::try_from(since.as_millis()).unwrap_or(i64::MAX)
        })
}

/// Marks a channel's cached posts as just viewed, so eviction trims it last.
pub fn touch_channel(conn: &Connection, channel_id: &str) -> Result<()> {
    conn.prepare_cached("UPDATE posts SET touched_at = ?2 WHERE channel_id = ?1")?
        .execute(params![channel_id, now_ms()])?;
    Ok(())
}

fn from_json<T: serde::de::DeserializeOwned + Default>(text: &str) -> T {
    serde_json::from_str(text).unwrap_or_default()
}

/// Inserts or updates posts in one go, with their reactions and files.
///
/// A post that carries a `pending_post_id` replaces the optimistic row with
/// that id (see [`replace_pending`]), whichever of the REST response or the
/// WebSocket `posted` event arrives first, so a send never shows twice. A
/// server post without one, as a channel fetch returns it, takes the place of
/// the oldest optimistic row it matches: same channel, author, thread and
/// text.
/// Reactions and files are taken from `metadata` and replace what was stored
/// for the post. Each channel's `since` cursor moves to the newest server
/// time seen. Call inside a transaction for batches.
pub fn insert_posts(conn: &Connection, posts: &[Post]) -> Result<()> {
    // State the partial index predicate explicitly. The caller only binds nonempty ids.
    let mut drop_pending = conn.prepare_cached(
        "DELETE FROM posts WHERE id != ?2
         AND (id = ?1 OR (pending_post_id != '' AND pending_post_id = ?1))",
    )?;
    let mut upsert = conn.prepare_cached(
        "INSERT INTO posts (id, channel_id, user_id, root_id, create_at, update_at, edit_at,
             delete_at, kind, message, reply_count, is_pinned, pending_post_id, props, metadata,
             touched_at, last_reply_at, participants, is_following, remote_id)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17,
             ?18, ?19, ?20)
         ON CONFLICT (id) DO UPDATE SET
             channel_id = excluded.channel_id, user_id = excluded.user_id,
             root_id = excluded.root_id, create_at = excluded.create_at,
             update_at = excluded.update_at, edit_at = excluded.edit_at,
             delete_at = excluded.delete_at, kind = excluded.kind,
             message = excluded.message, reply_count = excluded.reply_count,
             is_pinned = excluded.is_pinned, pending_post_id = excluded.pending_post_id,
             props = excluded.props, metadata = excluded.metadata,
             touched_at = excluded.touched_at, remote_id = excluded.remote_id,
             -- Only collapsed-threads fetches carry these; others keep them.
             last_reply_at = MAX(last_reply_at, excluded.last_reply_at),
             participants = CASE WHEN excluded.participants = '[]' THEN participants
                 ELSE excluded.participants END,
             is_following = COALESCE(excluded.is_following, is_following)",
    )?;
    let now = now_ms();
    let mut clear_reactions = conn.prepare_cached("DELETE FROM reactions WHERE post_id = ?1")?;
    let mut clear_files = conn.prepare_cached("DELETE FROM files WHERE post_id = ?1")?;
    let mut optimistic = conn.prepare_cached(
        "SELECT id FROM posts
         WHERE id = pending_post_id AND channel_id = ?1 AND user_id = ?2 AND root_id = ?3
             AND message = ?4 AND NOT EXISTS (SELECT 1 FROM posts WHERE id = ?5)
         ORDER BY create_at, rowid LIMIT 1",
    )?;
    for post in posts {
        let matched = if post.pending_post_id.is_empty() && post.delete_at == 0 {
            optimistic
                .query_row(
                    params![
                        post.channel_id,
                        post.user_id,
                        post.root_id,
                        post.message,
                        post.id
                    ],
                    |row| row.get::<_, String>(0),
                )
                .optional()?
        } else {
            None
        };
        let pending = matched.as_deref().unwrap_or(&post.pending_post_id);
        if !pending.is_empty() {
            drop_pending.execute(params![pending, post.id])?;
        }
        // Reactions and files live in their tables; keep the rest of metadata.
        let rest = PostMetadata {
            reactions: Vec::new(),
            files: Vec::new(),
            ..post.metadata.clone()
        };
        upsert.execute(params![
            post.id,
            post.channel_id,
            post.user_id,
            post.root_id,
            post.create_at,
            post.update_at,
            post.edit_at,
            post.delete_at,
            post.kind,
            post.message,
            post.reply_count,
            post.is_pinned,
            pending,
            json(&post.props),
            json(&rest),
            now,
            post.last_reply_at,
            json(&participant_ids(post)),
            post.is_following,
            post.remote_id
        ])?;
        clear_reactions.execute([&post.id])?;
        clear_files.execute([&post.id])?;
        // An optimistic row's times are the local clock's; cursors only
        // take the server's.
        if post.id != pending {
            note_seen(conn, post)?;
        }
        if post.delete_at == 0 {
            for reaction in &post.metadata.reactions {
                add_reaction(
                    conn,
                    &Reaction {
                        post_id: post.id.clone(),
                        ..reaction.clone()
                    },
                )?;
            }
            upsert_files(conn, &post.metadata.files)?;
        }
    }
    Ok(())
}

/// Swaps the optimistic row `pending_post_id` for the server's `post`. The
/// stored row is updated in place and keeps its place in the channel: the
/// server's `create_at` is the moment it accepted the send, at or just after
/// the local one, so nothing else sorts between them.
pub fn replace_pending(conn: &Connection, pending_post_id: &str, post: &Post) -> Result<()> {
    let post = Post {
        pending_post_id: pending_post_id.to_owned(),
        ..post.clone()
    };
    if post.id == pending_post_id {
        return insert_posts(conn, &[post]);
    }
    // Rename the optimistic row first so it keeps its rowid, unless the server
    // row already arrived (the WebSocket beat the REST response).
    let exists: bool = conn.query_row(
        "SELECT EXISTS (SELECT 1 FROM posts WHERE id = ?1)",
        [&post.id],
        |row| row.get(0),
    )?;
    if !exists {
        // Reactions point at the old id; the server's post brings its own.
        conn.execute(
            "DELETE FROM reactions WHERE post_id = ?1",
            [pending_post_id],
        )?;
        conn.execute(
            "UPDATE posts SET id = ?2 WHERE id = ?1",
            params![pending_post_id, post.id],
        )?;
    }
    insert_posts(conn, &[post])
}

/// Marks a deleted root's cached replies and its thread deleted too, as the
/// server deletes them with it: the thread leaves the Threads list and its
/// unread counts. A reply still in the outbox stays: the server never had
/// it, and its text is the user's to take back.
pub fn mark_replies_deleted(conn: &Connection, root_id: &str, delete_at: i64) -> Result<()> {
    const REPLIES: &str = "root_id = ?1 AND delete_at = 0
         AND id NOT IN (SELECT pending_post_id FROM outbox)";
    conn.execute(
        "UPDATE threads SET delete_at = ?2 WHERE id = ?1 AND delete_at = 0",
        params![root_id, delete_at.max(1)],
    )?;
    for table in ["reactions", "files"] {
        conn.execute(
            &format!("DELETE FROM {table} WHERE post_id IN (SELECT id FROM posts WHERE {REPLIES})"),
            [root_id],
        )?;
    }
    conn.execute(
        &format!(
            "UPDATE posts SET delete_at = ?2, message = '', props = '{{}}', metadata = '{{}}'
             WHERE {REPLIES}"
        ),
        params![root_id, delete_at.max(1)],
    )?;
    Ok(())
}

/// Marks a post deleted (`post_deleted`), clearing its text, reactions and
/// files. It stays so a `since` catch-up does not bring it back.
pub fn mark_deleted(conn: &Connection, post_id: &str, delete_at: i64) -> Result<()> {
    if let Some(channel_id) = conn
        .prepare_cached("SELECT channel_id FROM posts WHERE id = ?1")?
        .query_row([post_id], |row| row.get::<_, String>(0))
        .optional()?
    {
        advance_since(conn, &channel_since_key(&channel_id), delete_at)?;
    }
    conn.execute(
        "UPDATE posts SET delete_at = ?2, message = '', props = '{}', metadata = '{}'
         WHERE id = ?1",
        params![post_id, delete_at.max(1)],
    )?;
    // Thread IDs are root post IDs. The list and team badges both filter
    // on the thread's own deletion time, even after its post was evicted.
    conn.execute(
        "UPDATE threads SET delete_at = ?2 WHERE id = ?1 AND delete_at = 0",
        params![post_id, delete_at.max(1)],
    )?;
    conn.execute("DELETE FROM reactions WHERE post_id = ?1", [post_id])?;
    conn.execute("DELETE FROM files WHERE post_id = ?1", [post_id])?;
    Ok(())
}

/// Which slice of a channel to read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Window {
    /// The newest posts.
    Latest,
    /// Posts created strictly before this time, newest first, for scrolling up.
    Before(i64),
    /// Posts created strictly after this time, oldest first, for scrolling down.
    After(i64),
    /// Posts created from the first time to the second, both included,
    /// oldest first: a stretch of history away from the newest posts.
    Between(i64, i64),
}

const POST_COLUMNS: &str = "id, channel_id, user_id, root_id, create_at, update_at, edit_at,
    delete_at, kind, message, reply_count, is_pinned, pending_post_id, props, metadata,
    last_reply_at, participants, is_following, remote_id";

/// A root's repliers as stored: their ids, in the server's order.
fn participant_ids(post: &Post) -> Vec<&str> {
    post.participants
        .iter()
        .map(|user| user.id.as_str())
        .collect()
}

/// Users that carry only an id, as a post's `participants` do when the
/// server is not asked for the extended form.
fn id_users(ids: Vec<String>) -> Vec<matty_api::models::User> {
    ids.into_iter()
        .map(|id| matty_api::models::User {
            id,
            ..Default::default()
        })
        .collect()
}

fn post_from_row(row: &Row<'_>) -> rusqlite::Result<Post> {
    let props: String = row.get(13)?;
    let metadata: String = row.get(14)?;
    Ok(Post {
        id: row.get(0)?,
        channel_id: row.get(1)?,
        user_id: row.get(2)?,
        root_id: row.get(3)?,
        create_at: row.get(4)?,
        update_at: row.get(5)?,
        edit_at: row.get(6)?,
        delete_at: row.get(7)?,
        kind: row.get(8)?,
        message: row.get(9)?,
        reply_count: row.get(10)?,
        is_pinned: row.get(11)?,
        pending_post_id: row.get(12)?,
        props: from_json(&props),
        metadata: from_json(&metadata),
        last_reply_at: row.get(15)?,
        participants: id_users(from_json(&row.get::<_, String>(16)?)),
        is_following: row.get(17)?,
        remote_id: row.get(18)?,
        ..Post::default()
    })
}

/// Fills `metadata.reactions` and `metadata.files` for `posts` with one query
/// per table.
fn attach(conn: &Connection, posts: &mut [Post]) -> Result<()> {
    if posts.is_empty() {
        return Ok(());
    }
    let ids = json(&posts.iter().map(|p| p.id.as_str()).collect::<Vec<_>>());
    let index: HashMap<String, usize> = posts
        .iter()
        .enumerate()
        .map(|(i, p)| (p.id.clone(), i))
        .collect();
    let mut reactions = conn.prepare_cached(
        "SELECT post_id, user_id, emoji_name, create_at FROM reactions
         WHERE post_id IN (SELECT value FROM json_each(?1))
         ORDER BY create_at, user_id, emoji_name",
    )?;
    let mut rows = reactions.query([&ids])?;
    while let Some(row) = rows.next()? {
        let post_id: String = row.get(0)?;
        if let Some(&i) = index.get(&post_id) {
            posts[i].metadata.reactions.push(Reaction {
                post_id,
                user_id: row.get(1)?,
                emoji_name: row.get(2)?,
                create_at: row.get(3)?,
            });
        }
    }
    let mut files = conn.prepare_cached(&format!(
        "SELECT {FILE_COLUMNS} FROM files
         WHERE post_id IN (SELECT value FROM json_each(?1)) AND delete_at = 0
         ORDER BY create_at, id"
    ))?;
    let mut rows = files.query([&ids])?;
    while let Some(row) = rows.next()? {
        let file = file_from_row(row)?;
        if let Some(&i) = index.get(&file.post_id) {
            posts[i].metadata.files.push(file);
        }
    }
    Ok(())
}

/// Up to `limit` live posts of a channel in `create_at` order (oldest first),
/// with their reactions and files. With `roots_only`, replies are left out
/// (the channel view under Collapsed Reply Threads).
pub fn posts_window(
    conn: &Connection,
    channel_id: &str,
    window: Window,
    limit: usize,
    roots_only: bool,
) -> Result<Vec<Post>> {
    let (bound, order, time, until) = match window {
        Window::Latest => ("1", "DESC", 0, 0),
        Window::Before(time) => ("create_at < ?3", "DESC", time, 0),
        Window::After(time) => ("create_at > ?3", "ASC", time, 0),
        Window::Between(from, to) => ("create_at >= ?3 AND create_at <= ?4", "ASC", from, to),
    };
    let roots = if roots_only { "AND root_id = ''" } else { "" };
    let sql = format!(
        "SELECT {POST_COLUMNS} FROM posts
         WHERE channel_id = ?1 AND delete_at = 0 {roots} AND {bound}
         ORDER BY create_at {order}, id {order} LIMIT ?2"
    );
    let mut statement = conn.prepare_cached(&sql)?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let rows = if matches!(window, Window::Latest) {
        statement.query_map(params![channel_id, limit], post_from_row)?
    } else if matches!(window, Window::Between(..)) {
        statement.query_map(params![channel_id, limit, time, until], post_from_row)?
    } else {
        statement.query_map(params![channel_id, limit, time], post_from_row)?
    };
    let mut posts: Vec<Post> = rows.collect::<rusqlite::Result<_>>()?;
    if order == "DESC" {
        posts.reverse();
    }
    attach(conn, &mut posts)?;
    followed_threads(conn, &mut posts)?;
    Ok(posts)
}

/// Roots the user follows take their reply footer from the thread record,
/// which `thread_*` events keep current: following, who replied and when.
/// Fills in, for the roots among `posts`, whether the user follows their
/// thread and who replied, as the cache's thread records know them: a
/// search or a listing from the server leaves those out.
pub fn with_followed_threads(conn: &Connection, posts: &mut [Post]) -> Result<()> {
    followed_threads(conn, posts)
}

fn followed_threads(conn: &Connection, posts: &mut [Post]) -> Result<()> {
    let mut ids: Vec<&str> = posts
        .iter()
        .filter(|post| post.root_id.is_empty() && post.reply_count > 0)
        .map(|post| post.id.as_str())
        .collect();
    if ids.is_empty() {
        return Ok(());
    }
    ids.sort_unstable();
    ids.dedup();
    let json_ids = serde_json::to_string(&ids).unwrap_or_else(|_| "[]".to_owned());
    let mut statement = conn.prepare_cached(
        "SELECT id, is_following, participants, last_reply_at FROM threads
         WHERE id IN (SELECT value FROM json_each(?1))",
    )?;
    let found: HashMap<String, (bool, String, i64)> = statement
        .query_map([json_ids], |row| {
            Ok((
                row.get::<_, String>(0)?,
                (
                    row.get::<_, bool>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ),
            ))
        })?
        .collect::<rusqlite::Result<_>>()?;
    for post in posts
        .iter_mut()
        .filter(|post| post.root_id.is_empty() && post.reply_count > 0)
    {
        let Some((following, participants, last_reply_at)) = found.get(&post.id) else {
            continue;
        };
        post.is_following = Some(*following);
        let participants: Vec<String> = from_json(participants);
        if !participants.is_empty() {
            post.participants = id_users(participants);
        }
        post.last_reply_at = post.last_reply_at.max(*last_reply_at);
    }
    Ok(())
}

/// One post with its reactions and files, deleted or not.
pub fn post(conn: &Connection, post_id: &str) -> Result<Option<Post>> {
    let mut statement =
        conn.prepare_cached(&format!("SELECT {POST_COLUMNS} FROM posts WHERE id = ?1"))?;
    let Some(post) = statement.query_row([post_id], post_from_row).optional()? else {
        return Ok(None);
    };
    let mut posts = [post];
    attach(conn, &mut posts)?;
    let [post] = posts;
    Ok(Some(post))
}

/// Whether a cached post row exists for `post_id` (deleted or not).
pub fn exists(conn: &Connection, post_id: &str) -> Result<bool> {
    Ok(conn
        .prepare_cached("SELECT EXISTS (SELECT 1 FROM posts WHERE id = ?1)")?
        .query_row([post_id], |row| row.get(0))?)
}

/// Cached posts matching `ids` (deleted or not), with reactions and files.
pub fn posts_by_ids(conn: &Connection, ids: &[&str]) -> Result<Vec<Post>> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let json_ids = serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_owned());
    let sql =
        format!("SELECT {POST_COLUMNS} FROM posts WHERE id IN (SELECT value FROM json_each(?1))");
    let mut statement = conn.prepare_cached(&sql)?;
    let mut posts: Vec<Post> = statement
        .query_map([json_ids], post_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    attach(conn, &mut posts)?;
    Ok(posts)
}

/// Which of `ids` already exist in `posts` (deleted or not).
pub fn existing_ids(conn: &Connection, ids: &[&str]) -> Result<HashSet<String>> {
    if ids.is_empty() {
        return Ok(HashSet::new());
    }
    let json_ids = serde_json::to_string(ids).unwrap_or_else(|_| "[]".to_owned());
    let mut statement =
        conn.prepare_cached("SELECT id FROM posts WHERE id IN (SELECT value FROM json_each(?1))")?;
    let found = statement
        .query_map([json_ids], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(found)
}

/// Counts live posts in `channel_id` strictly newer than `after`.
pub fn count_after(
    conn: &Connection,
    channel_id: &str,
    after: i64,
    roots_only: bool,
) -> Result<usize> {
    let roots = if roots_only { "AND root_id = ''" } else { "" };
    let sql = format!(
        "SELECT COUNT(*) FROM posts
         WHERE channel_id = ?1 AND delete_at = 0 {roots} AND create_at > ?2"
    );
    let count: i64 = conn
        .prepare_cached(&sql)?
        .query_row(params![channel_id, after], |row| row.get(0))?;
    Ok(usize::try_from(count).unwrap_or(0))
}

/// Lightweight `create_at` index matching [`posts_window`] ordering and
/// optional post-`LIMIT` `floor` filtering without loading bodies or metadata.
pub fn window_index(
    conn: &Connection,
    channel_id: &str,
    window: Window,
    limit: usize,
    floor: Option<i64>,
    roots_only: bool,
) -> Result<Vec<i64>> {
    let roots = if roots_only { "AND root_id = ''" } else { "" };
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let timestamps = match window {
        Window::Latest => {
            if let Some(floor) = floor {
                let sql = format!(
                    "SELECT create_at FROM (
                         SELECT create_at, id FROM posts
                         WHERE channel_id = ?1 AND delete_at = 0 {roots}
                         ORDER BY create_at DESC, id DESC LIMIT ?2
                     ) WHERE create_at > ?3
                     ORDER BY create_at ASC, id ASC"
                );
                conn.prepare_cached(&sql)?
                    .query_map(params![channel_id, limit, floor], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            } else {
                let sql = format!(
                    "SELECT create_at FROM (
                         SELECT create_at, id FROM posts
                         WHERE channel_id = ?1 AND delete_at = 0 {roots}
                         ORDER BY create_at DESC, id DESC LIMIT ?2
                     ) ORDER BY create_at ASC, id ASC"
                );
                conn.prepare_cached(&sql)?
                    .query_map(params![channel_id, limit], |row| row.get(0))?
                    .collect::<rusqlite::Result<_>>()?
            }
        }
        Window::Between(from, to) => {
            let sql = format!(
                "SELECT create_at FROM posts
                 WHERE channel_id = ?1 AND delete_at = 0 {roots}
                   AND create_at >= ?3 AND create_at <= ?4
                 ORDER BY create_at ASC, id ASC LIMIT ?2"
            );
            conn.prepare_cached(&sql)?
                .query_map(params![channel_id, limit, from, to], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?
        }
        Window::Before(time) => {
            let sql = format!(
                "SELECT create_at FROM (
                     SELECT create_at, id FROM posts
                     WHERE channel_id = ?1 AND delete_at = 0 {roots} AND create_at < ?3
                     ORDER BY create_at DESC, id DESC LIMIT ?2
                 ) ORDER BY create_at ASC, id ASC"
            );
            conn.prepare_cached(&sql)?
                .query_map(params![channel_id, limit, time], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?
        }
        Window::After(time) => {
            let sql = format!(
                "SELECT create_at FROM posts
                 WHERE channel_id = ?1 AND delete_at = 0 {roots} AND create_at > ?3
                 ORDER BY create_at ASC, id ASC LIMIT ?2"
            );
            conn.prepare_cached(&sql)?
                .query_map(params![channel_id, limit, time], |row| row.get(0))?
                .collect::<rusqlite::Result<_>>()?
        }
    };
    Ok(timestamps)
}

/// A thread: the root then its live replies, oldest first, with reactions and
/// files. Without the root cached, only the replies that are.
pub fn thread(conn: &Connection, root_id: &str) -> Result<Vec<Post>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {POST_COLUMNS} FROM posts
         WHERE (id = ?1 OR root_id = ?1) AND delete_at = 0
         ORDER BY root_id != '', create_at, id"
    ))?;
    let mut posts: Vec<Post> = statement
        .query_map([root_id], post_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    attach(conn, &mut posts)?;
    // The root's Follow state, as the Threads list knows it.
    if posts.first().is_some_and(|first| first.id == root_id) {
        followed_threads(conn, &mut posts[..1])?;
    }
    Ok(posts)
}

/// A channel's live pinned posts as cached, with reactions and files, in
/// no particular order: the Pinned pane offline (#163).
pub fn pinned(conn: &Connection, channel_id: &str) -> Result<Vec<Post>> {
    // Predicate matches the `posts_pinned` partial index verbatim.
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {POST_COLUMNS} FROM posts
         WHERE channel_id = ?1 AND is_pinned != 0 AND delete_at = 0"
    ))?;
    let mut posts: Vec<Post> = statement
        .query_map([channel_id], post_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    attach(conn, &mut posts)?;
    Ok(posts)
}

/// Live cached posts in `team_id`'s channels and in direct and group
/// messages whose text holds any of `terms` as a whole word, ignoring case,
/// newest first: Recent mentions offline. A term may start with `@`, which
/// must then be there too.
pub fn mentioning(
    conn: &Connection,
    team_id: &str,
    terms: &[&str],
    limit: usize,
) -> Result<Vec<Post>> {
    let terms: Vec<String> = terms
        .iter()
        .map(|term| term.trim().to_lowercase())
        .filter(|term| !term.trim_start_matches('@').is_empty())
        .collect();
    if terms.is_empty() {
        return Ok(Vec::new());
    }
    find(conn, Some(team_id), 0, limit, |_, _, message| {
        let text = message.to_lowercase();
        terms.iter().any(|term| mentions(&text, term))
    })
}

/// Live cached posts in `team_id`'s channels and in direct and group
/// messages (all teams for `None`), newest first. Skip the first `skip`
/// results for which `matches(channel_id, user_id, message)` holds.
pub fn find(
    conn: &Connection,
    team_id: Option<&str>,
    skip: usize,
    limit: usize,
    mut matches: impl FnMut(&str, &str, &str) -> bool,
) -> Result<Vec<Post>> {
    // Keep JSON and other metadata out of the sort. Only decode the requested page.
    let mut statement = conn.prepare_cached(
        "SELECT rowid, channel_id, user_id, message FROM posts
         WHERE delete_at = 0 AND +channel_id IN
             (SELECT id FROM channels WHERE ?1 IS NULL OR team_id = ?1 OR team_id = '')
         ORDER BY create_at DESC",
    )?;
    let mut load = conn.prepare_cached(&format!(
        "SELECT {POST_COLUMNS} FROM posts WHERE rowid = ?1"
    ))?;
    let mut found = Vec::new();
    let mut skipped = 0;
    let rows = statement.query_map([team_id], |row| {
        let channel = row.get_ref(1)?.as_str()?;
        let author = row.get_ref(2)?.as_str()?;
        let message = row.get_ref(3)?.as_str()?;
        Ok(matches(channel, author, message).then_some(row.get::<_, i64>(0)?))
    })?;
    for row in rows {
        let Some(id) = row? else { continue };
        if skipped < skip {
            skipped += 1;
            continue;
        }
        found.push(load.query_row([id], post_from_row)?);
        if found.len() == limit {
            break;
        }
    }
    attach(conn, &mut found)?;
    Ok(found)
}

/// Whether lowercased `text` holds `term` with no word character either
/// side of it.
fn mentions(text: &str, term: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_' || c == '-' || c == '.';
    text.match_indices(term).any(|(at, _)| {
        let before = text[..at].chars().next_back();
        let after = text[at + term.len()..].chars().next();
        // "@ada." ends a sentence; "@ada.lovelace" is someone else.
        let after_word = after.is_some_and(|c| {
            word(c)
                && !(c == '.'
                    && text[at + term.len() + 1..]
                        .chars()
                        .next()
                        .is_none_or(|n| !word(n)))
        });
        !before.is_some_and(|c| word(c) || (c == '@' && !term.starts_with('@'))) && !after_word
    })
}

/// Records a reaction (`reaction_added`); repeating it changes nothing.
/// Ignored when the post is not cached. True when it was new.
pub fn add_reaction(conn: &Connection, reaction: &Reaction) -> Result<bool> {
    let added = conn
        .prepare_cached(
            "INSERT INTO reactions (post_id, user_id, emoji_name, create_at)
         SELECT ?1, ?2, ?3, ?4 WHERE EXISTS (SELECT 1 FROM posts WHERE id = ?1)
         ON CONFLICT (post_id, user_id, emoji_name) DO NOTHING",
        )?
        .execute(params![
            reaction.post_id,
            reaction.user_id,
            reaction.emoji_name,
            reaction.create_at
        ])?;
    Ok(added == 1)
}

/// Adds or removes an acknowledgement in the post's stored metadata
/// (`post_acknowledgement_added/removed`, #220), so who acknowledged shows
/// offline too. `false` when the post is not cached.
pub fn set_acknowledgement(
    conn: &Connection,
    ack: &matty_api::models::PostAcknowledgement,
    acknowledged: bool,
) -> Result<bool> {
    let Some(text) = conn
        .prepare_cached("SELECT metadata FROM posts WHERE id = ?1")?
        .query_row([&ack.post_id], |row| row.get::<_, String>(0))
        .optional()?
    else {
        return Ok(false);
    };
    let mut metadata: PostMetadata = from_json(&text);
    metadata
        .acknowledgements
        .retain(|kept| kept.user_id != ack.user_id);
    if acknowledged {
        metadata.acknowledgements.push(ack.clone());
    }
    conn.prepare_cached("UPDATE posts SET metadata = ?2 WHERE id = ?1")?
        .execute(params![ack.post_id, json(&metadata)])?;
    Ok(true)
}

/// Removes a reaction (`reaction_removed`).
pub fn remove_reaction(conn: &Connection, reaction: &Reaction) -> Result<()> {
    conn.prepare_cached(
        "DELETE FROM reactions WHERE post_id = ?1 AND user_id = ?2 AND emoji_name = ?3",
    )?
    .execute(params![
        reaction.post_id,
        reaction.user_id,
        reaction.emoji_name
    ])?;
    Ok(())
}

/// A post's reactions, oldest first.
pub fn reactions(conn: &Connection, post_id: &str) -> Result<Vec<Reaction>> {
    let mut statement = conn.prepare_cached(
        "SELECT post_id, user_id, emoji_name, create_at FROM reactions
         WHERE post_id = ?1 ORDER BY create_at, user_id, emoji_name",
    )?;
    let reactions = statement
        .query_map([post_id], |row| {
            Ok(Reaction {
                post_id: row.get(0)?,
                user_id: row.get(1)?,
                emoji_name: row.get(2)?,
                create_at: row.get(3)?,
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(reactions)
}

const FILE_COLUMNS: &str = "id, post_id, channel_id, name, extension, size, mime_type, width,
    height, has_preview, create_at, delete_at";

fn file_from_row(row: &Row<'_>) -> rusqlite::Result<FileInfo> {
    Ok(FileInfo {
        id: row.get(0)?,
        post_id: row.get(1)?,
        channel_id: row.get(2)?,
        name: row.get(3)?,
        extension: row.get(4)?,
        size: row.get(5)?,
        mime_type: row.get(6)?,
        width: row.get(7)?,
        height: row.get(8)?,
        has_preview_image: row.get(9)?,
        create_at: row.get(10)?,
        delete_at: row.get(11)?,
        ..FileInfo::default()
    })
}

/// Inserts or replaces file metadata.
pub fn upsert_files(conn: &Connection, files: &[FileInfo]) -> Result<()> {
    let mut statement = conn.prepare_cached(&format!(
        "INSERT OR REPLACE INTO files ({FILE_COLUMNS})
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)"
    ))?;
    for file in files {
        statement.execute(params![
            file.id,
            file.post_id,
            file.channel_id,
            file.name,
            file.extension,
            file.size,
            file.mime_type,
            file.width,
            file.height,
            file.has_preview_image,
            file.create_at,
            file.delete_at
        ])?;
    }
    Ok(())
}

/// A post's files, in upload order.
pub fn files_for_post(conn: &Connection, post_id: &str) -> Result<Vec<FileInfo>> {
    let mut statement = conn.prepare_cached(&format!(
        "SELECT {FILE_COLUMNS} FROM files WHERE post_id = ?1 AND delete_at = 0
         ORDER BY create_at, id"
    ))?;
    let files = statement
        .query_map([post_id], file_from_row)?
        .collect::<rusqlite::Result<_>>()?;
    Ok(files)
}

/// Saves a draft for a channel (`root_id` empty) or a thread. An empty draft
/// with no files deletes it.
pub fn upsert_draft(conn: &Connection, draft: &Draft) -> Result<()> {
    if draft.message.is_empty() && draft.file_ids.is_empty() {
        return delete_draft(conn, &draft.channel_id, &draft.root_id);
    }
    conn.prepare_cached(
        "INSERT INTO drafts (channel_id, root_id, message, file_ids, props, update_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)
         ON CONFLICT (channel_id, root_id) DO UPDATE SET
             message = excluded.message, file_ids = excluded.file_ids,
             props = excluded.props, update_at = excluded.update_at
         WHERE excluded.update_at >= drafts.update_at",
    )?
    .execute(params![
        draft.channel_id,
        draft.root_id,
        draft.message,
        json(&draft.file_ids),
        json(&draft.props),
        draft.update_at
    ])?;
    Ok(())
}

/// The draft for a channel or thread.
pub fn draft(conn: &Connection, channel_id: &str, root_id: &str) -> Result<Option<Draft>> {
    let draft = conn
        .prepare_cached(
            "SELECT message, file_ids, props, update_at FROM drafts
             WHERE channel_id = ?1 AND root_id = ?2",
        )?
        .query_row([channel_id, root_id], |row| {
            let file_ids: String = row.get(1)?;
            let props: String = row.get(2)?;
            Ok(Draft {
                channel_id: channel_id.to_owned(),
                root_id: root_id.to_owned(),
                message: row.get(0)?,
                file_ids: from_json(&file_ids),
                props: from_json(&props),
                update_at: row.get(3)?,
                ..Draft::default()
            })
        })
        .optional()?;
    Ok(draft)
}

/// Every stored draft, newest first: the sidebar marks their channels and
/// the composers restore them after a relaunch.
pub fn drafts(conn: &Connection) -> Result<Vec<Draft>> {
    let drafts = conn
        .prepare_cached(
            "SELECT channel_id, root_id, message, file_ids, props, update_at FROM drafts
             ORDER BY update_at DESC",
        )?
        .query_map([], |row| {
            let file_ids: String = row.get(3)?;
            let props: String = row.get(4)?;
            Ok(Draft {
                channel_id: row.get(0)?,
                root_id: row.get(1)?,
                message: row.get(2)?,
                file_ids: from_json(&file_ids),
                props: from_json(&props),
                update_at: row.get(5)?,
                ..Draft::default()
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(drafts)
}

/// Removes a draft (`draft_deleted`, or the message was sent).
pub fn delete_draft(conn: &Connection, channel_id: &str, root_id: &str) -> Result<()> {
    conn.prepare_cached("DELETE FROM drafts WHERE channel_id = ?1 AND root_id = ?2")?
        .execute([channel_id, root_id])?;
    Ok(())
}

/// A followed thread as the Threads view lists it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ThreadSummary {
    /// The root post's id.
    pub id: String,
    /// The root post's channel.
    pub channel_id: String,
    /// Replies in the thread.
    pub reply_count: i64,
    /// When the last reply arrived.
    pub last_reply_at: i64,
    /// When the user last read it.
    pub last_viewed_at: i64,
    /// Replies since then.
    pub unread_replies: i64,
    /// Mentions of the user in them.
    pub unread_mentions: i64,
    /// Ids of people who replied.
    pub participants: Vec<String>,
}

/// Inserts or replaces followed threads from `users/{id}/teams/{team}/threads`
/// (or `thread_updated`), and stores each root post.
pub fn upsert_threads(conn: &Connection, team_id: &str, threads: &[UserThread]) -> Result<()> {
    let mut statement = conn.prepare_cached(
        "INSERT INTO threads (id, team_id, channel_id, reply_count, last_reply_at,
             last_viewed_at, unread_replies, unread_mentions, is_following, participants, delete_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, 1, ?9, ?10)
         ON CONFLICT (id) DO UPDATE SET
             team_id = excluded.team_id, channel_id = excluded.channel_id,
             reply_count = excluded.reply_count, last_reply_at = excluded.last_reply_at,
             last_viewed_at = excluded.last_viewed_at,
             unread_replies = excluded.unread_replies,
             unread_mentions = excluded.unread_mentions, is_following = 1,
             participants = excluded.participants, delete_at = excluded.delete_at",
    )?;
    let mut root_lookup_ids: Vec<&str> = Vec::new();
    for thread in threads {
        let participants: Vec<&str> = thread.participants.iter().map(|u| u.id.as_str()).collect();
        statement.execute(params![
            thread.id,
            team_id,
            thread.post.channel_id,
            thread.reply_count,
            thread.last_reply_at,
            thread.last_viewed_at,
            thread.unread_replies,
            thread.unread_mentions,
            json(&participants),
            thread.delete_at
        ])?;
        if !thread.post.id.is_empty() && thread.post.metadata == PostMetadata::default() {
            root_lookup_ids.push(&thread.post.id);
        }
    }
    let cached_roots: HashMap<String, PostMetadata> = if root_lookup_ids.is_empty() {
        HashMap::new()
    } else {
        root_lookup_ids.sort_unstable();
        root_lookup_ids.dedup();
        posts_by_ids(conn, &root_lookup_ids)?
            .into_iter()
            .map(|post| (post.id, post.metadata))
            .collect()
    };
    let mut roots = Vec::with_capacity(threads.len());
    for thread in threads {
        if thread.post.id.is_empty() {
            continue;
        }
        // The threads API sends its roots without metadata: a cached
        // root keeps its files, reactions and previews.
        let mut root = match cached_roots.get(&thread.post.id) {
            Some(metadata) if thread.post.metadata == PostMetadata::default() => Post {
                metadata: metadata.clone(),
                ..thread.post.clone()
            },
            _ => thread.post.clone(),
        };
        // Its root comes with no reply count (`thread_updated` after the
        // user's own reply, or a Threads page); the thread's own count
        // keeps the channel's "N replies" footer.
        root.reply_count = root.reply_count.max(thread.reply_count);
        roots.push(root);
    }
    if !roots.is_empty() {
        insert_posts(conn, &roots)?;
    }
    Ok(())
}

/// Records that the user read a thread up to `viewed_at` (`thread_read_changed`).
pub fn mark_thread_read(
    conn: &Connection,
    thread_id: &str,
    viewed_at: i64,
    unread_replies: i64,
    unread_mentions: i64,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE threads SET last_viewed_at = ?2, unread_replies = ?3, unread_mentions = ?4
         WHERE id = ?1",
    )?
    .execute(params![
        thread_id,
        viewed_at,
        unread_replies,
        unread_mentions
    ])?;
    Ok(())
}

/// When the newest reply in a followed thread was posted, if the thread is
/// stored.
pub fn thread_last_reply_at(conn: &Connection, thread_id: &str) -> Result<Option<i64>> {
    Ok(conn
        .prepare_cached("SELECT last_reply_at FROM threads WHERE id = ?1")?
        .query_row([thread_id], |row| row.get(0))
        .optional()?)
}

/// Records that the user read every followed thread in a team, direct and
/// group messages' included, up to `viewed_at` ("Mark all as read" in the
/// Threads view).
pub fn mark_team_threads_read(conn: &Connection, team_id: &str, viewed_at: i64) -> Result<()> {
    conn.prepare_cached(
        "UPDATE threads SET last_viewed_at = MAX(last_viewed_at, ?2), unread_replies = 0,
             unread_mentions = 0
         WHERE (team_id = ?1 OR channel_id IN (SELECT id FROM channels WHERE team_id = ''))
           AND is_following = 1",
    )?
    .execute(params![team_id, viewed_at])?;
    Ok(())
}

/// Records that the user read every followed thread in a channel up to
/// `viewed_at`, as another client marking a conversation read does.
pub fn mark_channel_threads_read(
    conn: &Connection,
    channel_id: &str,
    viewed_at: i64,
) -> Result<()> {
    conn.prepare_cached(
        "UPDATE threads SET last_viewed_at = MAX(last_viewed_at, ?2), unread_replies = 0,
             unread_mentions = 0
         WHERE channel_id = ?1 AND is_following = 1",
    )?
    .execute(params![channel_id, viewed_at])?;
    Ok(())
}

/// Stops listing a thread the user unfollowed (`thread_follow_changed`).
pub fn set_following(conn: &Connection, thread_id: &str, following: bool) -> Result<()> {
    conn.prepare_cached("UPDATE threads SET is_following = ?2 WHERE id = ?1")?
        .execute(params![thread_id, following])?;
    Ok(())
}

/// Up to `limit` followed threads in a team, latest reply first, optionally
/// only those with unread replies. Threads in direct and group messages
/// belong to every team, as the server lists them. Only threads in
/// channels the user is in count: one the user left (perhaps while an
/// older Matty kept its threads) or that was archived is left out, as the
/// server's list leaves it.
pub fn threads(
    conn: &Connection,
    team_id: &str,
    unread_only: bool,
    limit: usize,
) -> Result<Vec<ThreadSummary>> {
    let unread = if unread_only {
        "AND th.unread_replies > 0"
    } else {
        ""
    };
    let mut statement = conn.prepare_cached(&format!(
        "SELECT th.id, th.channel_id, th.reply_count, th.last_reply_at, th.last_viewed_at,
                th.unread_replies, th.unread_mentions, th.participants
         FROM threads th
         JOIN channels ch ON ch.id = th.channel_id
         WHERE (th.team_id = ?1 OR ch.team_id = '')
           AND th.is_following = 1 AND th.delete_at = 0 AND ch.delete_at = 0 {unread}
           AND EXISTS (SELECT 1 FROM channel_members m WHERE m.channel_id = ch.id)
         ORDER BY th.last_reply_at DESC, th.id LIMIT ?2"
    ))?;
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let threads = statement
        .query_map(params![team_id, limit], |row| {
            let participants: String = row.get(7)?;
            Ok(ThreadSummary {
                id: row.get(0)?,
                channel_id: row.get(1)?,
                reply_count: row.get(2)?,
                last_reply_at: row.get(3)?,
                last_viewed_at: row.get(4)?,
                unread_replies: row.get(5)?,
                unread_mentions: row.get(6)?,
                participants: from_json(&participants),
            })
        })?
        .collect::<rusqlite::Result<_>>()?;
    Ok(threads)
}

/// The text of up to `limit` cached posts in a channel newer than `after`
/// that someone other than `user_id` wrote, newest first; with
/// `roots_only`, thread replies are left out.
pub fn unread_messages(
    conn: &Connection,
    channel_id: &str,
    user_id: &str,
    after: i64,
    roots_only: bool,
    limit: usize,
) -> Result<Vec<String>> {
    let limit = i64::try_from(limit).unwrap_or(i64::MAX);
    let messages = conn
        .prepare_cached(
            "SELECT message FROM posts
             WHERE channel_id = ?1 AND user_id != ?2 AND create_at > ?3 AND delete_at = 0
               AND (?4 = 0 OR root_id = '')
             ORDER BY create_at DESC LIMIT ?5",
        )?
        .query_map(
            params![channel_id, user_id, after, roots_only, limit],
            |row| row.get(0),
        )?
        .collect::<rusqlite::Result<_>>()?;
    Ok(messages)
}

/// The key under which a channel's `since` cursor is stored.
pub fn channel_since_key(channel_id: &str) -> String {
    format!("posts_since:{channel_id}")
}

/// The key for the WebSocket resume state.
pub const WS_RESUME_KEY: &str = "ws_resume";

/// A sync cursor's value.
pub fn cursor(conn: &Connection, key: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached("SELECT value FROM sync_cursors WHERE key = ?1")?
        .query_row([key], |row| row.get(0))
        .optional()?)
}

/// Sets a sync cursor.
pub fn set_cursor(conn: &Connection, key: &str, value: &str) -> Result<()> {
    conn.prepare_cached(
        "INSERT INTO sync_cursors (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = excluded.value",
    )?
    .execute([key, value])?;
    Ok(())
}

/// Moves a `since` cursor forward, never back: server timestamps only grow,
/// and an out-of-order write must not make the next catch-up miss posts.
pub fn advance_since(conn: &Connection, key: &str, at: i64) -> Result<i64> {
    conn.prepare_cached(
        "INSERT INTO sync_cursors (key, value) VALUES (?1, ?2)
         ON CONFLICT (key) DO UPDATE SET value = MAX(CAST(value AS INTEGER), CAST(excluded.value AS INTEGER))",
    )?
    .execute(params![key, at.to_string()])?;
    let value = cursor(conn, key)?.unwrap_or_default();
    Ok(value.parse().unwrap_or(at))
}

/// Changes a root post's reply count by `delta` when a reply arrives or is
/// deleted. Returns whether the root is cached.
pub fn add_replies(conn: &Connection, root_id: &str, delta: i64) -> Result<bool> {
    let changed = conn
        .prepare_cached("UPDATE posts SET reply_count = MAX(reply_count + ?2, 0) WHERE id = ?1")?
        .execute(params![root_id, delta])?;
    Ok(changed > 0)
}

/// A reply by `user_id` at `at` arrived under `root_id`: the root's reply
/// footer moves its last reply time and puts the author last among who
/// replied, as the server orders them. Ignored when the root is not cached.
pub fn note_reply(conn: &Connection, root_id: &str, user_id: &str, at: i64) -> Result<()> {
    let Some(stored) = conn
        .prepare_cached("SELECT participants FROM posts WHERE id = ?1")?
        .query_row([root_id], |row| row.get::<_, String>(0))
        .optional()?
    else {
        return Ok(());
    };
    let mut participants: Vec<String> = from_json(&stored);
    participants.retain(|id| id != user_id);
    participants.push(user_id.to_owned());
    conn.prepare_cached(
        "UPDATE posts SET last_reply_at = MAX(last_reply_at, ?2), participants = ?3
         WHERE id = ?1",
    )?
    .execute(params![root_id, at, json(&participants)])?;
    Ok(())
}

/// Whether any of `posts` is the root of a stored thread, so a Threads
/// list that shows it needs its fresh copy.
pub fn has_thread_root(conn: &Connection, posts: &[Post]) -> Result<bool> {
    if posts.is_empty() {
        return Ok(false);
    }
    let ids = json(
        &posts
            .iter()
            .map(|post| post.id.as_str())
            .collect::<Vec<_>>(),
    );
    Ok(conn
        .prepare_cached(
            "SELECT EXISTS (SELECT 1 FROM threads WHERE id IN (SELECT value FROM json_each(?1)))",
        )?
        .query_row([&ids], |row| row.get(0))?)
}

/// The team a followed thread is listed under, if cached: empty for one in
/// a direct or group message, which every team lists.
pub fn thread_team(conn: &Connection, thread_id: &str) -> Result<Option<String>> {
    Ok(conn
        .prepare_cached(
            "SELECT COALESCE(ch.team_id, th.team_id) FROM threads th
             LEFT JOIN channels ch ON ch.id = th.channel_id WHERE th.id = ?1",
        )?
        .query_row([thread_id], |row| row.get(0))
        .optional()?)
}

/// Drops a channel's cached posts, with their reactions and files, before a
/// fresh page replaces them. Posts still waiting in the outbox stay.
pub fn clear_channel(conn: &Connection, channel_id: &str) -> Result<usize> {
    let removed = conn
        .prepare_cached(
            "DELETE FROM posts WHERE channel_id = ?1
               AND id NOT IN (SELECT pending_post_id FROM outbox)",
        )?
        .execute([channel_id])?;
    conn.prepare_cached(
        "DELETE FROM files WHERE channel_id = ?1 AND post_id != ''
           AND post_id NOT IN (SELECT id FROM posts WHERE channel_id = ?1)",
    )?
    .execute([channel_id])?;
    Ok(removed)
}

/// Channels with cached posts, most recent post first.
pub fn cached_channels(conn: &Connection) -> Result<Vec<String>> {
    let mut statement = conn.prepare_cached(
        "SELECT channel_id FROM posts GROUP BY channel_id ORDER BY MAX(create_at) DESC",
    )?;
    let channels = statement
        .query_map([], |row| row.get(0))?
        .collect::<rusqlite::Result<_>>()?;
    Ok(channels)
}

/// The key for a team's thread-list `since` cursor.
pub fn threads_since_key(team_id: &str) -> String {
    format!("threads_since:{team_id}")
}

/// Moves a channel's `since` cursor to the newest server time on `post`.
pub fn note_seen(conn: &Connection, post: &Post) -> Result<()> {
    let at = post
        .update_at
        .max(post.create_at)
        .max(post.edit_at)
        .max(post.delete_at);
    if at > 0 && !post.channel_id.is_empty() {
        advance_since(conn, &channel_since_key(&post.channel_id), at)?;
    }
    Ok(())
}

/// Removes a post outright, as when the user discards an unsent message.
/// Unlike [`mark_deleted`], nothing is kept.
pub fn remove_post(conn: &Connection, post_id: &str) -> Result<bool> {
    let removed = conn
        .prepare_cached("DELETE FROM posts WHERE id = ?1")?
        .execute([post_id])?;
    conn.prepare_cached("DELETE FROM files WHERE post_id = ?1")?
        .execute([post_id])?;
    Ok(removed > 0)
}

/// The newest `create_at` among a channel's cached posts, or 0.
pub fn newest_create_at(conn: &Connection, channel_id: &str) -> Result<i64> {
    Ok(conn
        .prepare_cached("SELECT COALESCE(MAX(create_at), 0) FROM posts WHERE channel_id = ?1")?
        .query_row([channel_id], |row| row.get(0))?)
}

#[cfg(test)]
mod mention_tests {
    use super::mentions;

    #[test]
    fn a_mention_is_a_whole_word() {
        assert!(mentions("hey @ada, look", "@ada"));
        assert!(mentions("thanks @ada.", "@ada"));
        assert!(mentions("ada: the deploy is done", "ada"));
        assert!(!mentions("hey @ada.lovelace", "@ada"));
        assert!(!mentions("hey @adam", "@ada"));
        assert!(!mentions("canada", "ada"));
    }
}
