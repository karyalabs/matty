//! LRU eviction under a size cap (#31).

use matty_api::models::{Draft, Post, UserThread};
use matty_store::evict::{self, KEEP_POSTS_PER_CHANNEL};
use matty_store::media::{self, MediaCache};
use matty_store::{Store, posts};
use rusqlite::Connection;

const MB: i64 = 1024 * 1024;

fn post(id: String, channel: &str, at: i64) -> Post {
    Post {
        id,
        channel_id: channel.into(),
        user_id: "u".into(),
        create_at: at,
        message: "hello".into(),
        ..Post::default()
    }
}

fn count(conn: &Connection, sql: &str) -> i64 {
    conn.query_row(sql, [], |row| row.get(0)).unwrap()
}

#[test]
fn media_goes_least_recently_used_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let cache = MediaCache::new(dir.path());
    let blob = vec![7u8; MB as usize];
    let keys: Vec<String> = (0..20)
        .map(|i| media::emoji_key(&format!("e{i:02}"), 0))
        .collect();
    for key in &keys {
        cache.put(conn, key, &blob, "image/png").unwrap();
    }
    // Use the five oldest again, so they are now the newest.
    cache.touch_batch(conn, &keys[..5]).unwrap();
    assert!(evict::usage(conn, &cache).unwrap() > 20 * MB);

    let evicted = evict::evict_to(conn, &cache, 10 * MB, &[], KEEP_POSTS_PER_CHANNEL).unwrap();
    assert!(evicted.bytes_after <= 10 * MB, "{evicted:?}");
    assert_eq!(evicted.bytes_after, evict::usage(conn, &cache).unwrap());
    assert_eq!(evicted.posts, 0);
    for key in &keys[..5] {
        assert!(
            cache.get_untouched(conn, key).unwrap().is_some(),
            "{key} was used last"
        );
    }
    // The survivors are the most recently used ones: the five reused and
    // the newest of the rest.
    let kept: Vec<bool> = keys
        .iter()
        .map(|key| cache.get_untouched(conn, key).unwrap().is_some())
        .collect();
    let first_kept = kept[5..].iter().position(|&k| k).unwrap() + 5;
    assert!(kept[first_kept..].iter().all(|&k| k));
    assert_eq!(evicted.media, kept.iter().filter(|&&k| !k).count());

    // Under the cap, nothing happens.
    let again = evict::evict_to(conn, &cache, 10 * MB, &[], KEEP_POSTS_PER_CHANNEL).unwrap();
    assert_eq!((again.media, again.posts), (0, 0));
}

#[test]
fn history_trimming_spares_drafts_outbox_and_protected_posts() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let cache = MediaCache::new(dir.path());
    for channel in ["open", "old"] {
        let batch: Vec<Post> = (0..300)
            .map(|i| post(format!("{channel}{i:03}"), channel, i))
            .collect();
        posts::insert_posts(conn, &batch).unwrap();
    }
    // A followed thread whose root is old, and a send still in the outbox.
    posts::upsert_threads(
        conn,
        "t",
        &[UserThread {
            id: "old000".into(),
            post: post("old000".into(), "old", 0),
            ..UserThread::default()
        }],
    )
    .unwrap();
    conn.execute(
        "INSERT INTO outbox (pending_post_id, channel_id, message, created_at)
         VALUES ('old001', 'old', 'queued', 1)",
        [],
    )
    .unwrap();
    posts::upsert_draft(
        conn,
        &Draft {
            channel_id: "old".into(),
            message: "half written".into(),
            update_at: 1,
            ..Draft::default()
        },
    )
    .unwrap();

    let evicted = evict::evict_to(conn, &cache, 0, &["open"], 200).unwrap();
    assert_eq!(evicted.posts, 98);
    assert_eq!(
        count(conn, "SELECT COUNT(*) FROM posts WHERE channel_id = 'open'"),
        300
    );
    assert_eq!(
        count(conn, "SELECT COUNT(*) FROM posts WHERE channel_id = 'old'"),
        202
    );
    assert_eq!(
        count(
            conn,
            "SELECT MIN(create_at) FROM posts WHERE channel_id = 'old' AND create_at > 1"
        ),
        100
    );
    assert!(posts::post(conn, "old000").unwrap().is_some());
    assert!(posts::post(conn, "old001").unwrap().is_some());
    assert_eq!(count(conn, "SELECT COUNT(*) FROM outbox"), 1);
    assert_eq!(
        posts::draft(conn, "old", "").unwrap().unwrap().message,
        "half written"
    );
}

/// Media kept in the database is part of its size already.
#[test]
fn media_in_the_database_counts_once() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let cache = MediaCache::in_database();
    let blob = vec![7u8; 4 * MB as usize];
    cache.put(conn, "emoji/a/0", &blob, "image/png").unwrap();
    let used = evict::usage(conn, &cache).unwrap();
    assert!((4 * MB..6 * MB).contains(&used), "{used}");
}

#[test]
fn channels_viewed_longest_ago_are_trimmed_first() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let cache = MediaCache::new(dir.path());
    for channel in ["a", "b"] {
        let batch: Vec<Post> = (0..2000)
            .map(|i| Post {
                message: "x".repeat(200),
                ..post(format!("{channel}{i:04}"), channel, i)
            })
            .collect();
        posts::insert_posts(conn, &batch).unwrap();
    }
    conn.execute("UPDATE posts SET touched_at = 1 WHERE channel_id = 'a'", [])
        .unwrap();
    // The channel with the older posts, opened since.
    conn.execute("UPDATE posts SET touched_at = 0 WHERE channel_id = 'b'", [])
        .unwrap();
    posts::touch_channel(conn, "b").unwrap();
    // Just under the current size: trimming one channel is enough.
    let cap = evict::usage(conn, &cache).unwrap() - 1;
    evict::evict_to(conn, &cache, cap, &[], KEEP_POSTS_PER_CHANNEL).unwrap();
    assert_eq!(
        count(conn, "SELECT COUNT(*) FROM posts WHERE channel_id = 'a'"),
        200
    );
    assert_eq!(
        count(conn, "SELECT COUNT(*) FROM posts WHERE channel_id = 'b'"),
        2000
    );
}

/// Queued sends are what the user wrote and the server does not have yet
/// (#194): eviction down to nothing keeps every row as it was, in order,
/// with its optimistic post, uploaded file ids, offline files and failure.
#[test]
fn outbox_rows_survive_eviction() {
    use matty_store::outbox::{self, Outgoing};

    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let cache = MediaCache::new(dir.path());
    cache
        .put(
            conn,
            &media::emoji_key("big", 0),
            &vec![1u8; MB as usize],
            "image/png",
        )
        .unwrap();
    for channel in ["a", "b"] {
        let batch: Vec<Post> = (0..300)
            .map(|i| post(format!("{channel}{i:03}"), channel, i))
            .collect();
        posts::insert_posts(conn, &batch).unwrap();
    }
    // Sends written long ago, so their optimistic rows are the oldest.
    let queued: Vec<Outgoing> = [
        ("me:1", "a", vec!["f1".to_owned()], vec![], None),
        (
            "me:2",
            "a",
            vec![],
            vec!["/home/me/plan.pdf".to_owned()],
            None,
        ),
        ("me:3", "b", vec![], vec![], Some("refused".to_owned())),
        ("me:4", "a", vec![], vec![], None),
    ]
    .into_iter()
    .enumerate()
    .map(
        |(at, (id, channel, file_ids, local_files, last_error))| Outgoing {
            pending_post_id: id.into(),
            channel_id: channel.into(),
            message: format!("queued {id}"),
            file_ids,
            local_files,
            created_at: at as i64,
            attempts: 1,
            last_error,
            ..Outgoing::default()
        },
    )
    .collect();
    for outgoing in &queued {
        outbox::push(conn, outgoing).unwrap();
        posts::insert_posts(
            conn,
            &[Post {
                pending_post_id: outgoing.pending_post_id.clone(),
                message: outgoing.message.clone(),
                ..post(
                    outgoing.pending_post_id.clone(),
                    &outgoing.channel_id,
                    outgoing.created_at,
                )
            }],
        )
        .unwrap();
    }

    let evicted = evict::evict_to(conn, &cache, 0, &[], 10).unwrap();
    assert_eq!(evicted.media, 1);
    assert!(evicted.posts > 500, "{evicted:?}");

    let mut after = outbox::for_channel(conn, "a").unwrap();
    after.extend(outbox::for_channel(conn, "b").unwrap());
    let expected: Vec<&Outgoing> = ["me:1", "me:2", "me:4", "me:3"]
        .iter()
        .map(|id| queued.iter().find(|q| q.pending_post_id == *id).unwrap())
        .collect();
    assert_eq!(after.iter().collect::<Vec<_>>(), expected);
    for outgoing in &queued {
        let row = posts::post(conn, &outgoing.pending_post_id).unwrap();
        assert_eq!(
            row.map(|row| row.message),
            Some(outgoing.message.clone()),
            "{} lost its row",
            outgoing.pending_post_id
        );
    }
    // Sign out still clears them.
    assert_eq!(outbox::clear(conn).unwrap(), 4);
}

/// One media file that will not delete must not stop the pass: the others
/// go and the history is still trimmed.
#[test]
fn a_media_file_that_will_not_delete_does_not_stop_the_pass() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let cache = MediaCache::new(dir.path());
    let blob = vec![7u8; MB as usize];
    let keys: Vec<String> = (0..4)
        .map(|i| media::emoji_key(&format!("e{i}"), 0))
        .collect();
    cache.put(conn, &keys[0], &blob, "image/png").unwrap();
    // The stand-in for a file held open elsewhere: a folder in its place.
    let kind = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
    let stuck = std::fs::read_dir(kind.unwrap().path()).unwrap().next();
    let stuck = stuck.unwrap().unwrap().path();
    std::fs::remove_file(&stuck).unwrap();
    std::fs::create_dir(&stuck).unwrap();
    for key in &keys[1..] {
        cache.put(conn, key, &blob, "image/png").unwrap();
    }
    let posts: Vec<Post> = (0..400)
        .map(|i| post(format!("p{i:03}"), "c1", i))
        .collect();
    matty_store::posts::insert_posts(conn, &posts).unwrap();

    let evicted = evict::evict_to(conn, &cache, 0, &[], 10).unwrap();
    assert_eq!((evicted.media, evicted.stuck), (3, 1));
    let files = std::fs::read_dir(stuck.parent().unwrap()).unwrap().count();
    assert_eq!(files, 1, "only the stuck one is left");
    assert_eq!(count(conn, "SELECT COUNT(*) FROM media"), 1);
    assert_eq!(count(conn, "SELECT COUNT(*) FROM posts"), 10);
}

#[test]
fn another_file_goes_in_place_of_one_that_will_not_delete() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let cache = MediaCache::new(dir.path());
    let blob = vec![7u8; MB as usize];
    let put = |i: usize| {
        let key = media::emoji_key(&format!("e{i}"), 0);
        cache.put(conn, &key, &blob, "image/png").unwrap();
    };
    put(0);
    // The oldest, with a folder in its place.
    let kind = std::fs::read_dir(dir.path()).unwrap().next().unwrap();
    let stuck = std::fs::read_dir(kind.unwrap().path()).unwrap().next();
    let stuck = stuck.unwrap().unwrap().path();
    std::fs::remove_file(&stuck).unwrap();
    std::fs::create_dir(&stuck).unwrap();
    (1..6).for_each(put);

    let cap = evict::usage(conn, &cache).unwrap() - MB / 2;
    let evicted = evict::evict_to(conn, &cache, cap, &[], 10).unwrap();
    assert_eq!((evicted.media, evicted.stuck), (1, 1));
    assert!(evicted.bytes_after <= cap);
    // Under the limit, the next pass has nothing to do.
    let next = evict::evict_to(conn, &cache, cap, &[], 10).unwrap();
    assert_eq!((next.media, next.stuck), (0, 0));
}
