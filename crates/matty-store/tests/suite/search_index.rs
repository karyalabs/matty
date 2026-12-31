//! The full-text index over cached posts.

use matty_api::models::Post;
use matty_store::search_index::{self, Piece};
use matty_store::{Store, posts};

fn post(id: &str, message: &str) -> Post {
    Post {
        id: id.into(),
        channel_id: "c".into(),
        user_id: "u".into(),
        create_at: 1,
        update_at: 1,
        message: message.into(),
        ..Post::default()
    }
}

fn piece(text: &str) -> Piece {
    let prefix = text.ends_with('*');
    Piece {
        text: text.trim_end_matches('*').into(),
        prefix,
    }
}

/// The ids of the posts the index has for these pieces, in order.
fn held(store: &Store, pieces: &[&str], most: usize) -> Option<Vec<String>> {
    let pieces: Vec<Piece> = pieces.iter().map(|text| piece(text)).collect();
    let rows = search_index::rows(store.conn(), &pieces, most, 100).unwrap()?;
    let mut ids: Vec<String> = rows
        .iter()
        .map(|row| {
            store
                .conn()
                .query_row("SELECT id FROM posts WHERE rowid = ?1", [row], |r| r.get(0))
                .unwrap()
        })
        .collect();
    ids.sort();
    Some(ids)
}

#[test]
fn a_cache_without_the_index_says_so() {
    let store = Store::open_in_memory().unwrap();
    posts::insert_posts(store.conn(), &[post("a", "deploy now")]).unwrap();
    assert!(!search_index::exists(store.conn()).unwrap());
    assert_eq!(held(&store, &["deploy*"], 10), None);
}

#[test]
fn the_index_follows_posts_as_they_come_change_and_go() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    posts::insert_posts(conn, &[post("a", "Deploy now"), post("b", "a deployment")]).unwrap();
    search_index::build(conn).unwrap();
    // Building again changes nothing.
    search_index::build(conn).unwrap();
    assert_eq!(held(&store, &["deploy*"], 10).unwrap(), ["a", "b"]);
    assert_eq!(held(&store, &["deploy"], 10).unwrap(), ["a"]);
    assert_eq!(held(&store, &["deploy*", "now"], 10).unwrap(), ["a"]);
    assert_eq!(held(&store, &["zebra*"], 10).unwrap(), [""; 0]);

    posts::insert_posts(conn, &[post("c", "foo_bar deploys")]).unwrap();
    assert_eq!(held(&store, &["deploy*"], 10).unwrap(), ["a", "b", "c"]);
    // `_` is inside a word.
    assert_eq!(held(&store, &["bar*"], 10).unwrap(), [""; 0]);
    assert_eq!(held(&store, &["foo*"], 10).unwrap(), ["c"]);

    let mut edited = post("a", "rolled back");
    edited.update_at = 2;
    posts::insert_posts(conn, &[edited]).unwrap();
    assert_eq!(held(&store, &["deploy*"], 10).unwrap(), ["b", "c"]);
    assert_eq!(held(&store, &["rolled*"], 10).unwrap(), ["a"]);

    posts::mark_deleted(conn, "b", 5).unwrap();
    posts::remove_post(conn, "c").unwrap();
    assert_eq!(held(&store, &["deploy*"], 10).unwrap(), [""; 0]);
    conn.execute_batch(
        "INSERT INTO posts_search (posts_search, rank) VALUES ('integrity-check', 1)",
    )
    .unwrap();
}

/// A word in many posts is not looked up: the caller reads the newest
/// posts instead. A rarer word beside it still narrows the search.
#[test]
fn a_common_word_is_left_to_the_caller() {
    let store = Store::open_in_memory().unwrap();
    let many: Vec<Post> = (0..20)
        .map(|i| {
            post(
                &format!("p{i:02}"),
                if i == 3 { "deploy zebra" } else { "deploy" },
            )
        })
        .collect();
    posts::insert_posts(store.conn(), &many).unwrap();
    posts::insert_posts(store.conn(), &[post("q", "deployment")]).unwrap();
    search_index::build(store.conn()).unwrap();
    assert_eq!(held(&store, &["deploy*"], 20), None);
    assert_eq!(held(&store, &["deploy"], 19), None);
    assert_eq!(held(&store, &["deploy"], 20).map(|ids| ids.len()), Some(20));
    assert_eq!(
        held(&store, &["deploy*"], 21).map(|ids| ids.len()),
        Some(21)
    );
    assert_eq!(held(&store, &["deploy*", "zebra*"], 5).unwrap(), ["p03"]);
}

/// The index takes characters it does not know for letters, so a word
/// right after one is not in its list. Such posts come with every answer,
/// for the caller to read.
#[test]
fn posts_the_index_may_misread_come_with_every_answer() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    posts::insert_posts(conn, &[post("a", "🟢deployed"), post("b", "plain text")]).unwrap();
    search_index::build(conn).unwrap();
    posts::insert_posts(
        conn,
        &[post("c", "“quoted”"), post("d", "caf\u{e9} deployed")],
    )
    .unwrap();
    assert_eq!(held(&store, &["deployed*"], 10).unwrap(), ["a", "c", "d"]);
    assert_eq!(held(&store, &["zebra*"], 10).unwrap(), ["a", "c"]);
    // Too many of them to read: the caller searches as without an index.
    let pieces = [piece("zebra*")];
    assert_eq!(search_index::rows(conn, &pieces, 10, 1).unwrap(), None);
    let mut edited = post("a", "deployed");
    edited.update_at = 2;
    posts::insert_posts(conn, &[edited]).unwrap();
    assert_eq!(held(&store, &["zebra*"], 10).unwrap(), ["c"]);
}

/// The index is no part of the numbered schema, so a Matty from before it
/// opens the cache, and what that Matty writes is indexed by the cache's
/// own triggers.
#[test]
fn an_older_matty_opens_an_indexed_cache_and_keeps_the_index() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.sqlite");
    let version = {
        let store = Store::open(&path).unwrap();
        let before = matty_store::schema_version(store.conn()).unwrap();
        search_index::build(store.conn()).unwrap();
        assert_eq!(matty_store::schema_version(store.conn()).unwrap(), before);
        before
    };
    // As any Matty writes a post: plain SQL, knowing nothing of the index.
    let older = rusqlite::Connection::open(&path).unwrap();
    older
        .execute(
            "INSERT INTO posts (id, channel_id, user_id, create_at, message)
             VALUES ('old', 'c', 'u', 1, 'written by an older build')",
            [],
        )
        .unwrap();
    drop(older);
    let store = Store::open(&path).unwrap();
    assert_eq!(matty_store::schema_version(store.conn()).unwrap(), version);
    assert_eq!(held(&store, &["older*"], 10).unwrap(), ["old"]);
}

/// A damaged index fails every write of a post. Without it posts are stored
/// again, and it can be built anew.
#[test]
fn a_damaged_index_comes_off_and_can_be_built_again() {
    for damage in [
        "UPDATE posts_search_data SET block = x'ffffffff'",
        "DELETE FROM posts_search_data",
        // SQLite cannot open this one, not even to drop it.
        "DELETE FROM posts_search_config",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.sqlite");
        {
            let store = Store::open(&path).unwrap();
            let conn = store.conn();
            posts::insert_posts(conn, &[post("a", "deploy now")]).unwrap();
            search_index::build(conn).unwrap();
            // The app's connection may not write an index's own tables.
            let raw = rusqlite::Connection::open(&path).unwrap();
            raw.execute_batch(damage).unwrap();
        }
        let store = Store::open(&path).unwrap();
        let conn = store.conn();
        let error = posts::insert_posts(conn, &[post("b", "deploy later")]).expect_err(damage);
        assert!(error.may_be_damage(), "{damage}: {error:?}");

        assert!(search_index::remove(conn).unwrap(), "{damage}");
        assert!(!search_index::exists(conn).unwrap());
        assert!(!search_index::remove(conn).unwrap());
        assert_eq!(held(&store, &["deploy*"], 10), None);
        posts::insert_posts(conn, &[post("b", "deploy later")]).unwrap();

        search_index::build(conn).unwrap();
        let found = held(&store, &["deploy*"], 10).unwrap();
        assert_eq!(found, ["a", "b"], "{damage}");
    }
}

/// Pages of the index are garbage in the file, so SQLite can neither write
/// it nor drop it. The rest of the cache still takes writes, now and after
/// the next start, for another connection too.
#[test]
fn an_index_on_damaged_pages_comes_off_too() {
    let many: Vec<Post> = (0..3_000)
        .map(|i| {
            let mut post = post(&format!("p{i}"), &format!("word{i} \u{1f7e2}deployed"));
            post.create_at = i;
            post
        })
        .collect();
    for part in [
        "posts_search_data",
        "posts_search_idx",
        "posts_search_docsize",
        "posts_search_config",
        "posts_search_mixed",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("a.sqlite");
        let (size, root) = {
            let store = Store::open(&path).unwrap();
            let conn = store.conn();
            posts::insert_posts(conn, &many).unwrap();
            search_index::build(conn).unwrap();
            conn.query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
                .unwrap();
            let size: i64 = conn
                .query_row("PRAGMA page_size", [], |row| row.get(0))
                .unwrap();
            let root: i64 = conn
                .query_row(
                    "SELECT rootpage FROM sqlite_master WHERE name = ?1",
                    [part],
                    |row| row.get(0),
                )
                .unwrap();
            (size, root)
        };
        let mut file = std::fs::read(&path).unwrap();
        let at = ((root - 1) * size) as usize;
        file[at..at + size as usize].fill(0);
        std::fs::write(&path, file).unwrap();

        let store = Store::open(&path).unwrap();
        let other = Store::open(&path).unwrap();
        let conn = store.conn();
        let fresh = |id: &str| [post(id, "\u{1f7e2}fresh")];
        if let Err(error) = posts::insert_posts(conn, &fresh("lost")) {
            assert!(error.may_be_damage(), "{part}: {error:?}");
        }
        assert!(search_index::remove(conn).unwrap(), "{part}");
        assert!(conn.is_autocommit(), "{part}");
        assert!(!search_index::remove(conn).unwrap(), "{part}");
        posts::insert_posts(conn, &fresh("here")).unwrap();
        posts::insert_posts(other.conn(), &fresh("there")).unwrap();
        drop((store, other));

        let store = Store::open(&path).unwrap();
        posts::insert_posts(store.conn(), &fresh("later")).unwrap();
        search_index::build(store.conn()).unwrap();
        let found = held(&store, &["word7"], 10);
        // Every one of these posts is read whatever the index says.
        assert!(found.is_none(), "{part}");
        for id in ["here", "there", "later", "p7"] {
            assert!(posts::post(store.conn(), id).unwrap().is_some(), "{part}");
        }
    }
}
