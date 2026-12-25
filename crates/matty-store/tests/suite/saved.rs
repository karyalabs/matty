//! The web build's copy of the database, as the next launch opens it.

use matty_api::models::{Draft, Post};
use matty_store::media::{self, MediaCache};
use matty_store::outbox::{self, Outgoing};
use matty_store::{Store, posts, saved};

use super::count;

fn post(id: &str, channel: &str, at: i64) -> Post {
    Post {
        id: id.into(),
        channel_id: channel.into(),
        user_id: "u".into(),
        create_at: at,
        message: "hello ".repeat(40),
        ..Post::default()
    }
}

/// `store` as the next launch gets it.
fn reopened(store: &mut Store, trim_above: i64) -> Store {
    let bytes = store.conn_mut().serialize("main").unwrap().to_vec();
    let mut store = Store::open_snapshot(&bytes).unwrap();
    saved::settle(&mut store, trim_above).unwrap();
    store
}

#[test]
fn a_copy_keeps_the_messages_and_nothing_that_was_waiting_to_go_out() {
    let mut store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    posts::insert_posts(conn, &[post("p1", "c", 1)]).unwrap();
    // A send that may have reached the server after the copy was made.
    posts::insert_posts(conn, &[post("u:2", "c", 2)]).unwrap();
    outbox::push(
        conn,
        &Outgoing {
            pending_post_id: "u:2".into(),
            channel_id: "c".into(),
            ..Outgoing::default()
        },
    )
    .unwrap();
    // A delete that may have been undone, and a draft that may have gone.
    outbox::hold_delete(conn, "p1", 5).unwrap();
    let draft = Draft {
        channel_id: "c".into(),
        message: "half a thought".into(),
        update_at: 3,
        ..Draft::default()
    };
    posts::upsert_draft(conn, &draft).unwrap();
    posts::set_cursor(conn, "me", "u").unwrap();

    let store = reopened(&mut store, i64::MAX);
    let conn = store.conn();
    assert!(posts::post(conn, "p1").unwrap().is_some());
    assert_eq!(count(conn, "posts"), 1);
    assert_eq!(count(conn, "outbox"), 0);
    assert_eq!(count(conn, "drafts"), 0);
    assert!(outbox::held_deletes(conn).unwrap().is_empty());
    assert_eq!(posts::cursor(conn, "me").unwrap().as_deref(), Some("u"));
}

#[test]
fn a_copy_has_no_pictures() {
    let mut store = Store::open_in_memory().unwrap();
    let cache = MediaCache::in_memory();
    let key = media::avatar_key("u1", 7);
    cache
        .put(store.conn(), &key, b"a picture's bytes", "image/png")
        .unwrap();
    let got = cache.get(store.conn(), &key).unwrap().unwrap();
    assert_eq!(got.bytes, b"a picture's bytes");

    let bytes = store.conn_mut().serialize("main").unwrap().to_vec();
    assert!(!bytes.windows(17).any(|part| part == b"a picture's bytes"));

    // The next launch knows it has to fetch it again.
    let store = reopened(&mut store, i64::MAX);
    assert!(!cache.contains(store.conn(), &key).unwrap());
    assert!(cache.get(store.conn(), &key).unwrap().is_none());
}

#[test]
fn a_large_copy_is_trimmed_to_each_channels_newest_messages() {
    let mut store = Store::open_in_memory().unwrap();
    let tx = store.write().unwrap();
    for at in 0..1000 {
        posts::insert_posts(&tx, &[post(&format!("p{at:04}"), "c", at)]).unwrap();
    }
    tx.commit().unwrap();
    let before = store.conn_mut().serialize("main").unwrap().len();

    let mut store = reopened(&mut store, 100 * 1024);
    assert_eq!(count(store.conn(), "posts"), 200);
    assert!(posts::post(store.conn(), "p0999").unwrap().is_some());
    // The room it took goes too, so the next copy is small.
    let after = store.conn_mut().serialize("main").unwrap().len();
    assert!(after < before / 2, "{after} of {before}");
}

#[test]
fn a_damaged_copy_is_refused() {
    let mut store = Store::open_in_memory().unwrap();
    for at in 0..200 {
        posts::insert_posts(store.conn(), &[post(&format!("p{at:04}"), "c", at)]).unwrap();
    }
    let mut bytes = store.conn_mut().serialize("main").unwrap().to_vec();
    // The last pages hold messages: the header and schema still read.
    let end = bytes.len();
    bytes[end - 16 * 1024..].fill(0x5a);
    let mut store = Store::open_snapshot(&bytes).unwrap();
    assert!(saved::settle(&mut store, i64::MAX).is_err());
}
