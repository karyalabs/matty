//! A database file that is damaged: cut short, overwritten, or without a
//! table. Opening it says so, and [`Store::open_or_rebuild`] puts it aside
//! and starts again, taking the unsent messages and drafts along when they
//! can be read. A database that is only locked or too new stays put.

use std::path::Path;

use matty_api::models::Draft;
use matty_store::outbox::{self, Outgoing};
use matty_store::{LATEST_VERSION, Store, StoreError, damaged_copy, posts};

use super::count;

/// A database at `path` with enough in it to span many pages, closed.
fn filled(path: &Path) {
    let store = Store::open(path).unwrap();
    for n in 0..300 {
        store
            .conn()
            .execute(
                "INSERT INTO preferences (category, name, value) VALUES ('test', ?1, ?2)",
                rusqlite::params![n.to_string(), "x".repeat(500)],
            )
            .unwrap();
    }
}

fn rebuilds(path: &Path) {
    let before = std::fs::read(path).unwrap();
    assert!(Store::open(path).unwrap_err().is_damaged());
    let (mut store, rebuilt) = Store::open_or_rebuild(path).unwrap();
    let rebuilt = rebuilt.expect("it was rebuilt");
    assert_eq!(rebuilt.kept_as, damaged_copy(path));
    assert_eq!(std::fs::read(&rebuilt.kept_as).unwrap(), before);
    // The new one works, and is there at the next start.
    let tx = store.write().unwrap();
    posts::set_cursor(&tx, "k", "v").unwrap();
    tx.commit().unwrap();
    drop(store);
    let (store, rebuilt) = Store::open_or_rebuild(path).unwrap();
    assert_eq!(rebuilt, None);
    assert_eq!(
        posts::cursor(store.conn(), "k").unwrap().as_deref(),
        Some("v")
    );
}

#[test]
fn a_file_of_other_bytes_is_put_aside_and_a_new_database_begun() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    std::fs::write(&path, vec![0xA5; 10_000]).unwrap();
    rebuilds(&path);
}

#[test]
fn a_database_cut_short_is_put_aside_and_a_new_one_begun() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    filled(&path);
    let whole = std::fs::read(&path).unwrap();
    for keep in [50, 4096, 5000, whole.len() / 2, whole.len() - 4096] {
        std::fs::write(&path, &whole[..keep]).unwrap();
        rebuilds(&path);
    }
}

/// The old `-wal` file goes with the damaged file, not into the new one.
#[test]
fn the_damaged_database_takes_its_wal_file_along() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let wal = dir.path().join("account.sqlite-wal");
    // As a kill leaves them: the last write is still in the `-wal` file,
    // which does not hold the first page.
    filled(&path);
    let open = Store::open(&path).unwrap();
    posts::set_cursor(open.conn(), "old", "1").unwrap();
    let kept = std::fs::read(&wal).unwrap();
    assert!(!kept.is_empty());
    drop(open);
    std::fs::write(&path, vec![0xA5; 10_000]).unwrap();
    std::fs::write(&wal, &kept).unwrap();

    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert!(rebuilt.is_some());
    assert_ne!(std::fs::read(&wal).ok(), Some(kept));
    assert_eq!(posts::cursor(store.conn(), "old").unwrap(), None);
    assert_eq!(count(store.conn(), "preferences"), 0);
    let check: String = store
        .conn()
        .query_row("PRAGMA integrity_check", [], |row| row.get(0))
        .unwrap();
    assert_eq!(check, "ok");
}

#[test]
fn a_database_without_a_table_keeps_its_unsent_messages_and_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    {
        let store = Store::open(&path).unwrap();
        for (n, text) in ["first", "second"].into_iter().enumerate() {
            let outgoing = Outgoing {
                pending_post_id: format!("me:{n}"),
                channel_id: "c1".into(),
                message: text.into(),
                created_at: 10 + n as i64,
                ..Outgoing::default()
            };
            outbox::push(store.conn(), &outgoing).unwrap();
        }
        let shown = matty_api::models::Post {
            id: "me:0".into(),
            pending_post_id: "me:0".into(),
            channel_id: "c1".into(),
            message: "first".into(),
            ..Default::default()
        };
        let other = matty_api::models::Post {
            id: "p9".into(),
            channel_id: "c1".into(),
            ..Default::default()
        };
        posts::insert_posts(store.conn(), &[shown, other]).unwrap();
        let draft = Draft {
            channel_id: "c2".into(),
            message: "half a thought".into(),
            update_at: 5,
            ..Draft::default()
        };
        posts::upsert_draft(store.conn(), &draft).unwrap();
        store.conn().execute_batch("DROP TABLE emoji").unwrap();
    }
    assert!(matches!(
        Store::open(&path),
        Err(StoreError::MissingTable(table)) if table == "emoji"
    ));

    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    let rebuilt = rebuilt.expect("it was rebuilt");
    assert_eq!((rebuilt.sends, rebuilt.drafts), (2, 1));
    let queued = outbox::for_channel(store.conn(), "c1").unwrap();
    let texts: Vec<&str> = queued.iter().map(|send| send.message.as_str()).collect();
    assert_eq!(texts, ["first", "second"]);
    // The row that shows the first in its channel came along; what the
    // server has did not.
    assert!(posts::exists(store.conn(), "me:0").unwrap());
    assert!(!posts::exists(store.conn(), "p9").unwrap());
    let draft = posts::draft(store.conn(), "c2", "").unwrap().unwrap();
    assert_eq!(draft.message, "half a thought");
    assert_eq!(count(store.conn(), "emoji"), 0);
}

#[test]
fn a_locked_database_is_not_put_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    // A database that was never in WAL mode, and another process writing it.
    let other = rusqlite::Connection::open(&path).unwrap();
    other
        .execute_batch("CREATE TABLE theirs (n INTEGER); BEGIN EXCLUSIVE")
        .unwrap();
    let before = std::fs::read(&path).unwrap();
    let error = Store::open_or_rebuild(&path).unwrap_err();
    assert!(error.is_locked(), "{error}");
    assert!(!error.is_damaged());
    assert_eq!(std::fs::read(&path).unwrap(), before);
    assert!(!damaged_copy(&path).exists());
}

#[test]
fn a_database_from_a_newer_matty_is_not_put_aside() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    {
        let store = Store::open(&path).unwrap();
        store
            .conn()
            .execute(
                "UPDATE schema_version SET version = ?1",
                [LATEST_VERSION + 1],
            )
            .unwrap();
        posts::set_cursor(store.conn(), "theirs", "1").unwrap();
    }
    let error = Store::open_or_rebuild(&path).unwrap_err();
    assert!(matches!(error, StoreError::TooNew { .. }));
    assert!(!damaged_copy(&path).exists());
    let theirs = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(count(&theirs, "sync_cursors"), 1);
}

#[test]
fn an_empty_file_is_a_new_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    std::fs::write(&path, b"").unwrap();
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt, None);
    assert_eq!(
        matty_store::schema_version(store.conn()).unwrap(),
        LATEST_VERSION
    );
}

#[test]
fn signing_out_deletes_the_damaged_copy_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    std::fs::write(&path, vec![0xA5; 10_000]).unwrap();
    let (store, _) = Store::open_or_rebuild(&path).unwrap();
    drop(store);
    assert!(damaged_copy(&path).exists());
    matty_store::forget(&path, None).unwrap();
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
}
