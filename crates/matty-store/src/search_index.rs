//! A full-text index over the text of cached posts, for searches that name
//! no channel: without it such a search reads every post in the cache.
//!
//! It is not part of the numbered schema. [`build`] adds it to a cache
//! that has none (the engine does once a cache is large; a small one is
//! read whole sooner than the index would pay for itself), and triggers
//! and SQLite itself keep it right from then on, in
//! this Matty and in an older one that opens the same file: the schema
//! version does not move, so an older Matty still opens the cache.
//!
//! The index only narrows a search. It answers "which posts hold a word
//! that starts with these letters", and the caller still reads each of
//! those posts to decide, so a search finds what it found without it.

use rusqlite::{Connection, OptionalExtension as _};

use crate::Result;

/// Posts where a character outside ASCII comes right before an ASCII
/// letter, digit or `_`, as in "🟢deployed" or a word in curly quotes. The
/// index and the search do not agree on which of those characters are
/// part of a word (the index takes any it does not know for a letter), so
/// its word list cannot be trusted for these posts: a search reads them
/// all. Also any post with a Kelvin sign, the one character outside
/// ASCII whose lowercase is an ASCII letter, and any with a NUL, where
/// `GLOB` stops reading.
const MIXED: &str = "(message GLOB ('*[^' || char(1) || '-' || char(127) || '][0-9A-Za-z_]*')
    OR instr(message, char(8490)) > 0
    OR instr(CAST(message AS BLOB), x'00') > 0)";

/// `detail=none` keeps only which posts hold a word, a quarter of the size
/// of the usual index: the caller checks phrases itself. `_` is part of a
/// word, as the search has it.
fn create() -> String {
    format!(
        "
CREATE VIRTUAL TABLE posts_search USING fts5(
    message, content = 'posts', content_rowid = 'rowid', detail = none,
    tokenize = \"unicode61 remove_diacritics 0 tokenchars '_'\"
);
INSERT INTO posts_search (posts_search) VALUES ('rebuild');
-- Tidy the index less eagerly than it does by itself (at 4): storing a
-- page of posts takes half as long, and a search no longer.
INSERT INTO posts_search (posts_search, rank) VALUES ('automerge', 16);
-- How many posts hold each word. It stores nothing of its own.
CREATE VIRTUAL TABLE posts_search_words USING fts5vocab(posts_search, row);
CREATE TRIGGER posts_search_insert AFTER INSERT ON posts BEGIN
    INSERT INTO posts_search (rowid, message) VALUES (new.rowid, new.message);
END;
CREATE TRIGGER posts_search_delete AFTER DELETE ON posts BEGIN
    INSERT INTO posts_search (posts_search, rowid, message)
    VALUES ('delete', old.rowid, old.message);
END;
CREATE TRIGGER posts_search_update AFTER UPDATE OF message ON posts
WHEN old.message IS NOT new.message BEGIN
    INSERT INTO posts_search (posts_search, rowid, message)
    VALUES ('delete', old.rowid, old.message);
    INSERT INTO posts_search (rowid, message) VALUES (new.rowid, new.message);
END;
-- SQLite keeps this one itself, in any Matty.
CREATE INDEX posts_search_mixed ON posts (create_at) WHERE {MIXED};
"
    )
}

/// Whether the cache has the index.
pub fn exists(conn: &Connection) -> Result<bool> {
    let found = conn
        .prepare_cached(
            "SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = 'posts_search'",
        )?
        .query_row([], |_| Ok(()))
        .optional()?;
    Ok(found.is_some())
}

/// Adds the index over every cached post, and the triggers that keep it.
/// Nothing when it is there. One transaction, which the caller must not
/// hold: about three seconds for half a million posts.
pub fn build(conn: &Connection) -> Result<()> {
    if exists(conn)? {
        return Ok(());
    }
    in_one(conn, &create())
}

/// Takes the index off the cache; `false` when it has none. For when it is
/// damaged: every post stored goes through it, and fails then. The caller
/// must not hold a transaction.
pub fn remove(conn: &Connection) -> Result<bool> {
    if !conn.is_autocommit() {
        // The write that failed could not even be undone cleanly.
        let _ = conn.execute_batch("ROLLBACK");
    }
    let mut left =
        conn.prepare("SELECT 1 FROM sqlite_master WHERE name LIKE 'posts~_search%' ESCAPE '~'")?;
    if !left.exists([])? {
        return Ok(false);
    }
    drop(left);
    // The triggers go with the rest, and the word list before the index it
    // reads.
    let dropped = in_one(
        conn,
        "DROP TRIGGER IF EXISTS posts_search_insert;
         DROP TRIGGER IF EXISTS posts_search_delete;
         DROP TRIGGER IF EXISTS posts_search_update;
         DROP TABLE IF EXISTS posts_search_words;
         DROP TABLE IF EXISTS posts_search;
         DROP INDEX IF EXISTS posts_search_mixed;",
    );
    match dropped {
        Err(error) if error.may_be_damage() => forget(conn)?,
        dropped => dropped?,
    }
    Ok(true)
}

/// Takes the index out of the database's list of tables without touching
/// its pages: SQLite reads those to drop a table, and cannot when they are
/// damaged. They stay in the file, unused; nothing else refers to them.
pub(crate) fn forget(conn: &Connection) -> Result<()> {
    conn.execute_batch("PRAGMA writable_schema = ON")?;
    // Other connections read the list again when its version moves.
    let forgotten = conn
        .query_row("PRAGMA schema_version", [], |row| row.get::<_, i64>(0))
        .map_err(Into::into)
        .and_then(|version| {
            in_one(
                conn,
                &format!(
                    "DELETE FROM sqlite_master WHERE name LIKE 'posts~_search%' ESCAPE '~'
                         OR tbl_name LIKE 'posts~_search%' ESCAPE '~';
                     PRAGMA schema_version = {};",
                    version + 1
                ),
            )
        });
    // Also makes this connection read the list again.
    conn.execute_batch("PRAGMA writable_schema = RESET")?;
    forgotten
}

/// Runs `sql` in a transaction of its own. When it fails the whole of it is
/// undone with a plain `ROLLBACK`: releasing a savepoint writes, fails too
/// on a damaged page, and would leave the transaction open for good.
fn in_one(conn: &Connection, sql: &str) -> Result<()> {
    conn.execute_batch(&format!("BEGIN IMMEDIATE; {sql} COMMIT;"))
        .inspect_err(|_| {
            if !conn.is_autocommit() {
                let _ = conn.execute_batch("ROLLBACK");
            }
        })?;
    Ok(())
}

/// Part of a word a post must hold for a search to find it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Piece {
    /// Lowercase ASCII letters, digits and `_`.
    pub text: String,
    /// Whether a longer word that starts with it counts.
    pub prefix: bool,
}

/// The posts that may hold every piece, as row ids in no order: those the
/// index lists, and every post whose words it cannot be trusted with (at
/// most `most_mixed`). `None` when the cache has no index, when there are
/// more such posts, or when every piece is in more than `most` posts:
/// then reading the newest posts first finds a page soon, and sooner than
/// the index lists them. Pieces that common are not looked up, so the
/// posts found may lack them.
pub fn rows(
    conn: &Connection,
    pieces: &[Piece],
    most: usize,
    most_mixed: usize,
) -> Result<Option<Vec<i64>>> {
    if pieces.is_empty() || !exists(conn)? {
        return Ok(None);
    }
    let mut query = String::new();
    for (at, piece) in pieces.iter().enumerate() {
        debug_assert!(!piece.text.is_empty());
        debug_assert!(
            piece
                .text
                .bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        );
        if pieces[..at].contains(piece) || !held_by_at_most(conn, piece, most)? {
            continue;
        }
        if !query.is_empty() {
            query.push_str(" AND ");
        }
        query.push('"');
        query.push_str(&piece.text);
        query.push_str(if piece.prefix { "\"*" } else { "\"" });
    }
    if query.is_empty() {
        return Ok(None);
    }
    let mut mixed = conn.prepare_cached(&format!(
        "SELECT rowid FROM posts INDEXED BY posts_search_mixed WHERE {MIXED} LIMIT ?1"
    ))?;
    let mut rows = mixed
        .query_map([most_mixed as i64 + 1], |row| row.get(0))?
        .collect::<rusqlite::Result<Vec<i64>>>()?;
    if rows.len() > most_mixed {
        return Ok(None);
    }
    let mut statement =
        conn.prepare_cached("SELECT rowid FROM posts_search WHERE posts_search MATCH ?1")?;
    for row in statement.query_map([query], |row| row.get(0))? {
        rows.push(row?);
    }
    rows.sort_unstable();
    rows.dedup();
    Ok(Some(rows))
}

/// Whether no more than `most` posts hold the piece, counting a post once
/// for each of its words that start with a prefix. It stops counting at
/// the first word that is too common.
fn held_by_at_most(conn: &Connection, piece: &Piece, most: usize) -> Result<bool> {
    // The word itself first: listing its posts stops as soon as there are
    // too many, and counting them does not.
    let mut posts = conn.prepare_cached(
        "SELECT rowid FROM posts_search WHERE posts_search MATCH ?1 LIMIT 1 OFFSET ?2",
    )?;
    if posts.exists((format!("\"{}\"", piece.text), most as i64))? {
        return Ok(false);
    }
    if !piece.prefix {
        return Ok(true);
    }
    // Every word that starts with the piece sorts before the piece with
    // its last character one higher; `z` is below `{`, so that is ASCII.
    let mut end = piece.text.clone().into_bytes();
    if let Some(last) = end.last_mut() {
        *last += 1;
    }
    let end = String::from_utf8_lossy(&end);
    let mut statement =
        conn.prepare_cached("SELECT doc FROM posts_search_words WHERE term >= ?1 AND term < ?2")?;
    let mut rows = statement.query((&piece.text, end.as_ref()))?;
    let mut held = 0;
    while let Some(row) = rows.next()? {
        held += row.get::<_, i64>(0)?;
        if held > most as i64 {
            return Ok(false);
        }
    }
    Ok(true)
}
