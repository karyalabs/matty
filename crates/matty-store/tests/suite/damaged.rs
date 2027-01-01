//! A database file that is damaged: cut short, overwritten, or without a
//! table. Opening it says so, and [`Store::open_or_rebuild`] puts it aside
//! and starts again, taking the unsent messages and drafts along when they
//! can be read. A database that is only locked or too new stays put.

use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Barrier};

use matty_api::models::Draft;
use matty_store::outbox::{self, Outgoing};
use matty_store::{LATEST_VERSION, Store, StoreError, damaged_copy, posts, search_index, unsent};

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
    assert!(std::fs::read(&rebuilt.kept_as).unwrap() == before);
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

/// A database with a message to send, a draft, a read made offline and a
/// held delete, closed.
fn with_unsent(path: &Path) {
    let store = Store::open(path).unwrap();
    let outgoing = Outgoing {
        pending_post_id: "me:0".into(),
        channel_id: "c1".into(),
        message: "unsent text".into(),
        created_at: 10,
        ..Outgoing::default()
    };
    outbox::push(store.conn(), &outgoing).unwrap();
    let draft = Draft {
        channel_id: "c2".into(),
        message: "half a thought".into(),
        update_at: 5,
        ..Draft::default()
    };
    posts::upsert_draft(store.conn(), &draft).unwrap();
    unsent::keep(store.conn(), unsent::Read::Channel, "c1", 7).unwrap();
    unsent::keep(store.conn(), unsent::Read::Thread, "root", 8).unwrap();
    outbox::hold_delete(store.conn(), "p1", 99).unwrap();
    posts::set_cursor(store.conn(), "since:c1", "5").unwrap();
}

/// The page where `item`, a table or an index, begins, from 0.
fn root_page(path: &Path, item: &str) -> usize {
    let conn = rusqlite::Connection::open(path).unwrap();
    let root: isize = conn
        .query_row(
            "SELECT rootpage FROM sqlite_schema WHERE name = ?1",
            [item],
            |row| row.get(0),
        )
        .unwrap();
    root.cast_unsigned() - 1
}

/// Overwrites the page where `item`, a table or an index, begins.
fn spoil(path: &Path, item: &str) {
    let root = root_page(path, item);
    let conn = rusqlite::Connection::open(path).unwrap();
    let page: isize = conn
        .query_row("PRAGMA page_size", [], |row| row.get(0))
        .unwrap();
    drop(conn);
    let page = page.cast_unsigned();
    let mut bytes = std::fs::read(path).unwrap();
    bytes[root * page..(root + 1) * page].fill(0xA5);
    std::fs::write(path, bytes).unwrap();
}

/// Such a file opens, and every read of the table fails at every start.
#[test]
fn a_bad_page_where_any_table_or_index_begins_is_found_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let whole = dir.path().join("whole.sqlite");
    with_unsent(&whole);
    let items: Vec<(String, bool)> = rusqlite::Connection::open(&whole)
        .unwrap()
        .prepare(
            "SELECT name, coalesce(sql, '') LIKE '% WHERE %' FROM sqlite_schema WHERE rootpage > 0",
        )
        .unwrap()
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    assert!(items.len() > 40);
    for (n, (item, partial)) in items.iter().enumerate() {
        // Checked only when it is used.
        if *partial {
            continue;
        }
        let path = dir.path().join(format!("{n}.sqlite"));
        std::fs::copy(&whole, &path).unwrap();
        spoil(&path, item);
        let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
        let rebuilt = rebuilt.unwrap_or_else(|| panic!("{item} was not found damaged"));
        if ["channels", "teams", "posts", "users"].contains(&item.as_str()) {
            assert_eq!((rebuilt.sends, rebuilt.drafts, rebuilt.marks), (1, 1, 3));
        }
        assert_eq!(count(store.conn(), "channels"), 0);
    }
}

/// A damaged search index is taken off by itself, so it is no reason to
/// begin the cache again.
#[test]
fn a_damaged_search_index_does_not_cost_the_cache() {
    let dir = tempfile::tempdir().unwrap();
    let whole = dir.path().join("whole.sqlite");
    with_unsent(&whole);
    let store = Store::open(&whole).unwrap();
    let post = matty_api::models::Post {
        id: "p1".into(),
        channel_id: "c1".into(),
        message: "a word".into(),
        ..Default::default()
    };
    posts::insert_posts(store.conn(), &[post]).unwrap();
    search_index::build(store.conn()).unwrap();
    let parts: Vec<String> = store
        .conn()
        .prepare("SELECT name FROM sqlite_schema WHERE name LIKE 'posts_search%' AND rootpage > 0")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    drop(store);
    assert!(parts.len() > 3);
    for (n, part) in parts.iter().enumerate() {
        let path = dir.path().join(format!("{n}.sqlite"));
        std::fs::copy(&whole, &path).unwrap();
        spoil(&path, part);
        let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
        assert_eq!(rebuilt, None, "{part}");
        assert!(search_index::remove(store.conn()).unwrap(), "{part}");
        assert!(posts::exists(store.conn(), "p1").unwrap(), "{part}");
    }
}

/// The sidebar's tables are read whole, so a page in their middle counts too.
#[test]
fn a_bad_page_inside_a_table_of_the_sidebar_is_found_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    filled(&path);
    let mut bytes = std::fs::read(&path).unwrap();
    // The last page that holds only what `filled` wrote.
    let page = bytes
        .chunks(4096)
        .rposition(|page| page[0] == 0x0D && page.windows(300).any(|part| part == [b'x'; 300]))
        .unwrap();
    bytes[page * 4096..(page + 1) * 4096].fill(0xA5);
    std::fs::write(&path, bytes).unwrap();
    assert!(Store::open(&path).is_ok());
    assert!(Store::open_or_rebuild(&path).unwrap().1.is_some());
}

/// Whatever is kept for the server comes along, also a kind that is newer
/// than this test.
#[test]
fn every_unsent_mark_comes_along() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let store = Store::open(&path).unwrap();
    for key in ["unsent_draft:c1\n", "unsent_preference:a\nb", "since:c1"] {
        posts::set_cursor(store.conn(), key, "v").unwrap();
    }
    drop(store);
    drop_table(&path, "emoji");
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt.unwrap().marks, 2);
    assert_eq!(posts::cursor(store.conn(), "since:c1").unwrap(), None);
}

/// Takes `table` out of the database at `path`: damage that leaves the rest
/// readable.
fn drop_table(path: &Path, table: &str) {
    let conn = rusqlite::Connection::open(path).unwrap();
    conn.execute_batch(&format!("DROP TABLE {table}")).unwrap();
}

fn wal(path: &Path) -> PathBuf {
    PathBuf::from(format!("{}-wal", path.display()))
}

/// As a kill leaves them: the message to send is only in the `-wal` file,
/// which has to go with the damaged file to be read from there.
#[test]
fn a_message_that_is_only_in_the_wal_file_comes_along() {
    let dir = tempfile::tempdir().unwrap();
    let live = dir.path().join("live.sqlite");
    let path = dir.path().join("account.sqlite");
    let open = Store::open(&live).unwrap();
    let checkpoint = "PRAGMA wal_checkpoint(TRUNCATE)";
    open.conn().query_row(checkpoint, [], |_| Ok(())).unwrap();
    let outgoing = Outgoing {
        pending_post_id: "me:0".into(),
        channel_id: "c1".into(),
        message: "unsent text".into(),
        created_at: 10,
        ..Outgoing::default()
    };
    outbox::push(open.conn(), &outgoing).unwrap();
    open.conn().execute_batch("DROP TABLE emoji").unwrap();
    std::fs::copy(&live, &path).unwrap();
    std::fs::copy(wal(&live), wal(&path)).unwrap();
    drop(open);
    let kept = std::fs::read(wal(&path)).unwrap();
    assert!(!kept.is_empty());

    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    let rebuilt = rebuilt.expect("it was rebuilt");
    assert_eq!(rebuilt.sends, 1);
    assert_eq!(outbox::for_channel(store.conn(), "c1").unwrap().len(), 1);
    // The new database has a `-wal` file of its own.
    assert_ne!(std::fs::read(wal(&path)).ok(), Some(kept));
    assert_eq!(count(store.conn(), "emoji"), 0);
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

#[test]
fn a_database_without_its_outbox_keeps_its_drafts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    drop_table(&path, "outbox");
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert!(rebuilt.is_some());
    assert!(posts::draft(store.conn(), "c2", "").unwrap().is_some());
}

#[test]
fn a_database_without_its_drafts_keeps_its_unsent_messages() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    drop_table(&path, "drafts");
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert!(rebuilt.is_some());
    assert_eq!(outbox::for_channel(store.conn(), "c1").unwrap().len(), 1);
}

/// Both are kept as sync cursors and nowhere else; what the server has
/// again is not carried.
#[test]
fn reads_made_offline_and_held_deletes_come_along() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    drop_table(&path, "emoji");
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert!(rebuilt.is_some());
    let conn = store.conn();
    let channels = unsent::kept(conn, unsent::Read::Channel).unwrap();
    assert_eq!(channels, [("c1".to_owned(), 7)]);
    let threads = unsent::kept(conn, unsent::Read::Thread).unwrap();
    assert_eq!(threads, [("root".to_owned(), 8)]);
    assert_eq!(outbox::held_deletes(conn).unwrap(), [("p1".to_owned(), 99)]);
    assert_eq!(posts::cursor(conn, "since:c1").unwrap(), None);
}

/// The new database is empty when it opens, and tidying up then would take
/// every copy older than a week for one that no send needs.
#[cfg(unix)]
#[test]
fn an_old_unsent_message_keeps_its_attached_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let folder = outbox::copies_dir(&path).join("tray-1");
    std::fs::create_dir_all(&folder).unwrap();
    let file = folder.join("pasted.png");
    std::fs::write(&file, b"png").unwrap();
    {
        let store = Store::open(&path).unwrap();
        let outgoing = Outgoing {
            pending_post_id: "me:0".into(),
            channel_id: "c1".into(),
            message: "with a picture".into(),
            created_at: 10,
            local_files: vec![file.to_string_lossy().into_owned()],
            ..Outgoing::default()
        };
        outbox::push(store.conn(), &outgoing).unwrap();
    }
    drop_table(&path, "emoji");
    let ten_days = std::time::Duration::from_secs(10 * 24 * 60 * 60);
    let long_ago = std::time::SystemTime::now() - ten_days;
    let opened = std::fs::File::open(&folder).unwrap();
    opened.set_modified(long_ago).unwrap();

    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert!(rebuilt.is_some());
    assert_eq!(outbox::for_channel(store.conn(), "c1").unwrap().len(), 1);
    assert!(file.exists(), "the send came along, its file did not");
}

/// The first copy may be the only place the unsent text still is: a file
/// cut short is put aside with nothing carried over.
#[test]
fn a_second_damaged_file_does_not_replace_the_first_copy() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    let mut bytes = std::fs::read(&path).unwrap();
    bytes.truncate(5000);
    std::fs::write(&path, &bytes).unwrap();
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt.unwrap().kept_as, damaged_copy(&path));
    drop(store);
    std::fs::write(&path, vec![0xA5; 10_000]).unwrap();
    let (_store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    let second = rebuilt.expect("it was rebuilt").kept_as;
    assert_ne!(second, damaged_copy(&path));
    assert!(std::fs::read(&second).unwrap() == vec![0xA5; 10_000]);
    assert!(std::fs::read(damaged_copy(&path)).unwrap() == bytes);
}

/// A failing disk must not fill itself with copies: the first stays, and
/// of the later ones only the newest few. Signing out deletes them all.
#[test]
fn only_a_few_damaged_copies_are_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let other = dir.path().join("other.sqlite.damaged");
    std::fs::write(&other, b"another account's").unwrap();
    let mut last = PathBuf::new();
    for round in 0..6u8 {
        std::fs::write(&path, vec![round; 10_000]).unwrap();
        let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
        last = rebuilt.expect("it was rebuilt").kept_as;
        drop(store);
    }
    // By the byte each was filled with.
    let mut kept: Vec<u8> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|file| file.to_string_lossy().contains("account.sqlite.damaged"))
        .map(|file| std::fs::read(file).unwrap()[0])
        .collect();
    kept.sort_unstable();
    assert_eq!(kept, [0, 4, 5]);
    assert_eq!(std::fs::read(&last).unwrap()[0], 5);
    assert_eq!(std::fs::read(damaged_copy(&path)).unwrap()[0], 0);

    matty_store::forget(&path, None).unwrap();
    let left: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert_eq!(left, [other]);
}

/// Two Mattys over one data folder, such as a debug and a release build,
/// find the same damaged file. One rebuilds it and the other opens what the
/// first began: the copy is the damaged file, both write the same database
/// and what was unsent is carried over once.
#[test]
fn two_openers_of_one_damaged_file_rebuild_it_once() {
    for round in 0..60u64 {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        with_unsent(&path);
        drop_table(&path, "emoji");
        let before = std::fs::read(&path).unwrap();
        let barrier = Arc::new(Barrier::new(2));
        let openers: Vec<_> = (0..2)
            .map(|n| {
                let (path, barrier) = (path.clone(), barrier.clone());
                std::thread::spawn(move || {
                    barrier.wait();
                    // The second starts at many moments of the first's work.
                    if n == 1 && round % 3 != 0 {
                        let wait = std::time::Duration::from_micros((round * 37) % 3000);
                        std::thread::park_timeout(wait);
                    }
                    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
                    posts::set_cursor(store.conn(), &format!("writer{n}"), "1").unwrap();
                    (store, rebuilt)
                })
            })
            .collect();
        let opened: Vec<_> = openers.into_iter().map(|t| t.join().unwrap()).collect();
        let rebuilt = opened.iter().filter(|(_, rebuilt)| rebuilt.is_some());
        assert_eq!(rebuilt.count(), 1, "round {round}");
        drop(opened);
        let copy = std::fs::read(damaged_copy(&path)).unwrap();
        assert!(
            copy == before,
            "round {round}: the copy is not the damaged file"
        );
        let store = Store::open(&path).unwrap();
        for n in 0..2 {
            let written = posts::cursor(store.conn(), &format!("writer{n}")).unwrap();
            assert!(
                written.is_some(),
                "round {round}: writer {n} wrote elsewhere"
            );
        }
        assert_eq!(outbox::for_channel(store.conn(), "c1").unwrap().len(), 1);
        assert!(posts::draft(store.conn(), "c2", "").unwrap().is_some());
    }
}

fn not_rebuilt(path: &Path, what: &str) {
    for _ in 0..2 {
        let (store, rebuilt) = Store::open_or_rebuild(path).unwrap();
        assert_eq!(rebuilt, None, "{what}");
        drop(store);
        assert!(!damaged_copy(path).exists(), "{what}");
    }
}

/// The check for missing tables must never take a healthy database for a
/// damaged one: every shipped schema, upgraded at once or step by step.
#[test]
fn a_database_of_any_version_is_not_put_aside() {
    let fixture = |version: i64| {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("fixtures/db")
            .join(format!("v{version}.sqlite"))
    };
    let dir = tempfile::tempdir().unwrap();
    for version in 1..=LATEST_VERSION {
        let path = dir.path().join(format!("at-once-{version}.sqlite"));
        std::fs::copy(fixture(version), &path).unwrap();
        not_rebuilt(&path, &format!("the fixture of version {version}"));
        let path = dir.path().join(format!("stepwise-{version}.sqlite"));
        std::fs::copy(fixture(version), &path).unwrap();
        for step in version..=LATEST_VERSION {
            drop(Store::open_at_version(&path, step).unwrap());
        }
        not_rebuilt(&path, &format!("version {version}, step by step"));
        let path = dir.path().join(format!("new-{version}.sqlite"));
        drop(Store::open_at_version(&path, version).unwrap());
        not_rebuilt(&path, &format!("a new database at version {version}"));
    }
    not_rebuilt(&dir.path().join("new.sqlite"), "a new database");
}

#[test]
fn tables_matty_does_not_know_are_not_damage() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    {
        let store = Store::open(&path).unwrap();
        let more = "CREATE TABLE theirs (a TEXT); CREATE VIEW seen AS SELECT 1; ANALYZE;";
        store.conn().execute_batch(more).unwrap();
    }
    not_rebuilt(&path, "more tables");
}

#[test]
fn what_is_not_damage_stays_where_it_is() {
    let dir = tempfile::tempdir().unwrap();
    // A folder in the file's place.
    let path = dir.path().join("folder.sqlite");
    std::fs::create_dir(&path).unwrap();
    assert!(!Store::open_or_rebuild(&path).unwrap_err().is_damaged());
    assert!(path.is_dir() && !damaged_copy(&path).exists());

    // Some other program's database.
    let path = dir.path().join("theirs.sqlite");
    {
        let theirs = rusqlite::Connection::open(&path).unwrap();
        let precious = "CREATE TABLE posts (mine TEXT); INSERT INTO posts VALUES ('precious');";
        theirs.execute_batch(precious).unwrap();
    }
    assert!(!Store::open_or_rebuild(&path).unwrap_err().is_damaged());
    assert!(!damaged_copy(&path).exists());
    let theirs = rusqlite::Connection::open(&path).unwrap();
    assert_eq!(count(&theirs, "posts"), 1);

    // A database a killed Matty left, its last writes still in the `-wal`
    // file, and one that another connection has open.
    let live = dir.path().join("live.sqlite");
    let open = Store::open(&live).unwrap();
    for n in 0..50 {
        posts::set_cursor(open.conn(), &format!("k{n}"), &"y".repeat(2000)).unwrap();
    }
    let left = dir.path().join("left.sqlite");
    std::fs::copy(&live, &left).unwrap();
    std::fs::copy(wal(&live), wal(&left)).unwrap();
    not_rebuilt(&left, "left by a kill");
    not_rebuilt(&live, "open elsewhere");
}

/// What a kill leaves at any moment of a rebuild, the next start ends: the
/// text is in the database that is opened, not only in the copy.
#[test]
fn a_rebuild_that_was_killed_halfway_is_finished_at_the_next_start() {
    let kept = |path: &Path| {
        let (store, _) = Store::open_or_rebuild(path).unwrap();
        let sends = outbox::for_channel(store.conn(), "c1").unwrap();
        assert_eq!(sends.len(), 1, "the unsent message");
        assert_eq!(sends[0].message, "unsent text");
    };
    let beside = |path: &Path, suffix: &str| {
        let mut name = path.as_os_str().to_owned();
        name.push(suffix);
        PathBuf::from(name)
    };

    // While the new database was made: the damaged one is still in place.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    drop_table(&path, "emoji");
    std::fs::write(beside(&path, ".rebuilding"), b"half").unwrap();
    kept(&path);

    // Once the damaged one had moved, before the new one took its place.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    std::fs::rename(&path, beside(&path, ".rebuilding")).unwrap();
    std::fs::write(damaged_copy(&path), b"the damaged one").unwrap();
    kept(&path);
    assert!(!beside(&path, ".rebuilding").exists());

    // Between the `-wal` file and the database it belongs to: the copy of
    // that file is not deleted by the next one.
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    filled(&path);
    let bytes = std::fs::read(&path).unwrap();
    std::fs::write(&path, &bytes[..bytes.len() / 2]).unwrap();
    std::fs::write(wal(&damaged_copy(&path)), b"what was typed").unwrap();
    let (_store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt.unwrap().kept_as, damaged_copy(&path));
    let typed = std::fs::read(wal(&damaged_copy(&path))).unwrap();
    assert_eq!(typed, b"what was typed");
}

/// Another Matty that hangs while it holds the lock keeps this one from
/// rebuilding, not from opening.
#[test]
fn a_lock_that_is_never_let_go_does_not_keep_a_database_shut() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    let held = std::fs::File::create(dir.path().join("account.sqlite.rebuild-lock")).unwrap();
    held.lock().unwrap();
    let (_store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt, None);
    drop(held);
}

/// Leaves the mark that an engine leaves when it meets damage.
fn suspect(path: &Path) -> PathBuf {
    let mark = PathBuf::from(format!("{}.suspect", path.display()));
    std::fs::write(&mark, []).unwrap();
    mark
}

/// A cache of more than a hundred pages: many posts, some of them long, and enough
/// sends, drafts and marks that each kind is on several pages.
fn large(path: &Path) {
    let mut store = Store::open(path).unwrap();
    let tx = store.write().unwrap();
    let long = |n: i64| {
        format!(
            "{n} {}",
            "word ".repeat(if n % 50 == 0 { 2000 } else { 40 })
        )
    };
    let made = (0..300).map(|n| matty_api::models::Post {
        id: format!("p{n}"),
        channel_id: format!("c{}", n % 7),
        message: long(n),
        create_at: n,
        ..Default::default()
    });
    posts::insert_posts(&tx, &made.collect::<Vec<_>>()).unwrap();
    for n in 0..60 {
        let outgoing = Outgoing {
            pending_post_id: format!("me:{n}"),
            channel_id: "c1".into(),
            message: long(n),
            created_at: n,
            ..Outgoing::default()
        };
        outbox::push(&tx, &outgoing).unwrap();
        let draft = Draft {
            channel_id: format!("c{n}"),
            message: long(n),
            ..Draft::default()
        };
        posts::upsert_draft(&tx, &draft).unwrap();
        posts::set_cursor(&tx, &format!("since:c{n}"), "5").unwrap();
        unsent::keep(&tx, unsent::Read::Channel, &format!("c{n}"), n).unwrap();
    }
    tx.commit().unwrap();
}

fn spoil_page(whole: &[u8], page: usize, path: &Path) {
    let mut bytes = whole.to_vec();
    bytes[page * 4096..(page + 1) * 4096].fill(0xA5);
    std::fs::write(path, bytes).unwrap();
}

/// Whichever page is damaged, a cache with the mark opens whole again, and all
/// that was typed comes along except what is on that very page. Two kinds of
/// page lead to others, and without one SQLite reads nothing of them, here as
/// little as before: the few that say which tables there are, and the first
/// of a table. What they led to is still in the copy.
#[test]
fn a_bad_page_anywhere_is_healed_and_costs_only_what_is_on_it() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    large(&path);
    let whole = std::fs::read(&path).unwrap();
    let pages = whole.len() / 4096;
    assert!(pages > 100, "{pages}");
    let roots: Vec<usize> = ["outbox", "drafts", "sync_cursors"]
        .map(|table| root_page(&path, table))
        .to_vec();
    // In four parts at once, each on a file of its own.
    let part = |part: usize| {
        let path = dir.path().join(format!("{part}.sqlite"));
        let (mut found_by_mark, mut of_schema, mut lost) = (0, 0, [0; 3]);
        for page in (part..pages).step_by(4) {
            spoil_page(&whole, page, &path);
            let unmarked =
                Store::open_or_rebuild(&path).is_ok_and(|(_, rebuilt)| rebuilt.is_none());
            found_by_mark += usize::from(unmarked);
            let _ = matty_store::forget(&path, None);
            spoil_page(&whole, page, &path);
            let mark = suspect(&path);
            let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
            let rebuilt = rebuilt.unwrap_or_else(|| panic!("page {page} was not found"));
            assert!(!mark.exists());
            let schema = "SELECT count(*) FROM sqlite_schema";
            if rusqlite::Connection::open(&rebuilt.kept_as)
                .unwrap()
                .query_row(schema, [], |_| Ok(()))
                .is_err()
            {
                of_schema += 1;
            } else {
                let left = [rebuilt.sends, rebuilt.drafts, rebuilt.marks];
                let gone = left.map(|left| 60 - left);
                let most = if roots.contains(&page) { 60 } else { 35 };
                assert!(gone.iter().sum::<usize>() <= most, "page {page}: {gone:?}");
                assert!(gone.iter().filter(|gone| **gone > 0).count() <= 1);
                for (lost, gone) in lost.iter_mut().zip(gone) {
                    *lost += usize::from(gone > 0);
                }
            }
            assert_eq!(count(store.conn(), "outbox"), rebuilt.sends as i64);
            drop(store);
            matty_store::forget(&path, None).unwrap();
        }
        (found_by_mark, of_schema, lost)
    };
    let parts = std::thread::scope(|scope| {
        let parts = [0, 1, 2, 3].map(|n| {
            scope.spawn({
                let part = &part;
                move || part(n)
            })
        });
        parts.map(|part| part.join().unwrap())
    });
    let found_by_mark: usize = parts.iter().map(|part| part.0).sum();
    let of_schema: usize = parts.iter().map(|part| part.1).sum();
    let lost: usize = parts.iter().flat_map(|part| part.2).sum();
    assert!(found_by_mark > 30, "{found_by_mark}");
    assert!(of_schema < 15, "{of_schema}");
    // Only the pages of the three tables themselves cost anything.
    assert!(lost < pages / 3, "{lost}");
}

#[test]
fn a_cache_that_was_only_suspected_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    large(&path);
    let store = Store::open(&path).unwrap();
    search_index::build(store.conn()).unwrap();
    drop(store);
    let mark = suspect(&path);
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt, None);
    assert!(!mark.exists());
    assert_eq!(count(store.conn(), "posts"), 300);
    assert!(search_index::exists(store.conn()).unwrap());
    drop(store);

    // Damage in the search index alone costs the index.
    spoil(&path, "posts_search_data");
    suspect(&path);
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt, None);
    assert_eq!(count(store.conn(), "posts"), 300);
    assert!(!search_index::exists(store.conn()).unwrap());
}

/// The list of free pages belongs to no table, and every write may need it.
#[test]
fn a_damaged_list_of_free_pages_is_healed() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    large(&path);
    let conn = rusqlite::Connection::open(&path).unwrap();
    conn.execute_batch("DELETE FROM posts").unwrap();
    drop(conn);
    let whole = std::fs::read(&path).unwrap();
    let first = u32::from_be_bytes(whole[32..36].try_into().unwrap());
    assert!(first > 0);
    for wrong in [0, 0xA5] {
        let mut bytes = whole.clone();
        bytes[(first as usize - 1) * 4096..first as usize * 4096].fill(wrong);
        std::fs::write(&path, bytes).unwrap();
        suspect(&path);
        let rebuilt = Store::open_or_rebuild(&path).unwrap().1.unwrap();
        assert_eq!((rebuilt.sends, rebuilt.drafts, rebuilt.marks), (60, 60, 60));
    }
}

/// A page of posts that [`Store::open_or_rebuild`] finds only with the mark.
fn with_a_bad_page_of_posts(path: &Path) {
    large(path);
    let whole = std::fs::read(path).unwrap();
    let page = whole
        .chunks(4096)
        .position(|page| page.windows(8).any(|part| part == b"277 word"))
        .unwrap();
    spoil_page(&whole, page, path);
}

/// Another Matty goes on writing to the file it has open.
#[test]
fn a_damaged_cache_that_is_in_use_is_not_moved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_a_bad_page_of_posts(&path);
    let other = Store::open(&path).unwrap();
    let mark = suspect(&path);
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt, None);
    assert!(mark.exists(), "for the next start");
    posts::set_cursor(other.conn(), "unsent_x", "v").unwrap();
    drop((store, other));
    let (_, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt.unwrap().marks, 61);
}

/// What opens is still good for most things.
#[test]
fn a_damaged_cache_that_cannot_be_replaced_is_used_as_it_is() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_a_bad_page_of_posts(&path);
    let mark = suspect(&path);
    let in_the_way = PathBuf::from(format!("{}.rebuilding-journal", path.display()));
    std::fs::create_dir(&in_the_way).unwrap();
    std::fs::write(in_the_way.join("file"), []).unwrap();
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt, None);
    assert!(mark.exists());
    assert_eq!(outbox::for_channel(store.conn(), "c1").unwrap().len(), 60);
}

/// Any read or write that meets the damage leaves the mark, once.
#[test]
fn damage_met_while_running_is_healed_at_the_next_start() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_a_bad_page_of_posts(&path);
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt, None);
    assert!(!store.note_damage().unwrap());
    let read = (0..300).any(|n| posts::post(store.conn(), &format!("p{n}")).is_err());
    assert!(read);
    assert!(store.note_damage().unwrap());
    assert!(!store.note_damage().unwrap());
    drop(store);
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    let rebuilt = rebuilt.unwrap();
    assert_eq!((rebuilt.sends, rebuilt.drafts, rebuilt.marks), (60, 60, 60));
    // Reading the damaged file did not count against the new one.
    assert!(!store.note_damage().unwrap());
    drop(store);
    assert_eq!(Store::open_or_rebuild(&path).unwrap().1, None);
}

/// The message of every row of `table` that can be read by its number, by
/// its key.
fn by_number(path: &Path, table: &str, key: &str) -> BTreeMap<String, String> {
    let conn = rusqlite::Connection::open(path).unwrap();
    let text = if table == "sync_cursors" {
        "value"
    } else {
        "message"
    };
    let Ok(mut one) = conn.prepare(&format!(
        "SELECT {key}, {text} FROM {table} NOT INDEXED WHERE rowid = ?1"
    )) else {
        return BTreeMap::new();
    };
    (1..=130)
        .filter_map(|n| {
            one.query_row([n], |row| Ok((row.get(0)?, row.get(1)?)))
                .ok()
        })
        .filter(|(key, _): &(String, String)| !key.starts_with("since:"))
        .collect()
}

/// Wrong bytes do not always fail to read: one flipped bit or a page that is
/// a copy of another puts rows out of order, and a search then misses some
/// or never ends. Every row that is still there as it was comes along.
#[test]
fn rows_out_of_order_come_along() {
    let dir = tempfile::tempdir().unwrap();
    let whole = dir.path().join("whole.sqlite");
    large(&whole);
    let tables = [
        ("outbox", "pending_post_id"),
        ("drafts", "channel_id"),
        ("sync_cursors", "key"),
    ];
    let bytes = std::fs::read(&whole).unwrap();
    let was = tables.map(|(table, key)| by_number(&whole, table, key));
    assert_eq!(was.each_ref().map(BTreeMap::len), [60; 3]);
    // The pages of the three: each says something that only it has.
    let marks: [&[u8]; 3] = [b"me:", b" word word", b"unsent_"];
    let posts = |page: &[u8]| page.windows(6).any(|part| part == b"277 wo");
    let own: Vec<usize> = (0..bytes.len() / 4096)
        .filter(|page| {
            let page = &bytes[page * 4096..(page + 1) * 4096];
            page[0] == 0x0D && !posts(page) && marks.iter().any(|mark| holds(page, mark))
        })
        .collect();
    let drafts = own.len().saturating_sub(40);
    let mut seed = 88_172_645_463_325_252_u64;
    let mut random = |below: usize| {
        seed ^= seed << 13;
        seed ^= seed >> 7;
        seed ^= seed << 17;
        (seed % below as u64) as usize
    };
    let mut rebuilds = 0;
    for round in 0..80 {
        // The latest pages hold what was written last: sends, drafts, marks.
        let page = own[drafts + random(own.len() - drafts)];
        let mut odd = bytes.clone();
        if round % 4 == 0 {
            let other = own[random(own.len())];
            odd.copy_within(other * 4096..(other + 1) * 4096, page * 4096);
        } else {
            odd[page * 4096 + random(4096)] ^= 1 << random(8);
        }
        let path = dir.path().join(format!("{round}.sqlite"));
        std::fs::write(&path, odd).unwrap();
        let readable = tables.map(|(table, key)| by_number(&path, table, key));
        suspect(&path);
        let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
        drop(store);
        rebuilds += usize::from(rebuilt.is_some());
        for (((table, key), was), readable) in tables.iter().zip(&was).zip(readable) {
            let now: BTreeSet<String> = all_keys(&path, table, key);
            for (one, text) in readable {
                if was.get(&one) == Some(&text) {
                    assert!(now.contains(&one), "round {round}: {table} lost {one}");
                }
            }
        }
    }
    assert!(rebuilds > 20, "{rebuilds}");
}

fn holds(page: &[u8], part: &[u8]) -> bool {
    page.windows(part.len()).any(|window| window == part)
}

fn all_keys(path: &Path, table: &str, key: &str) -> BTreeSet<String> {
    rusqlite::Connection::open(path)
        .unwrap()
        .prepare(&format!("SELECT {key} FROM {table} NOT INDEXED"))
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .flatten()
        .collect()
}

/// A page of the search index that is a copy of one of the outbox's leads to
/// the outbox's own pages. Dropping the index would free them, and the next
/// writes would go over the messages.
#[test]
fn a_search_index_that_shares_pages_with_the_outbox_does_not_take_them_along() {
    let dir = tempfile::tempdir().unwrap();
    let whole = dir.path().join("whole.sqlite");
    large(&whole);
    let store = Store::open(&whole).unwrap();
    search_index::build(store.conn()).unwrap();
    drop(store);
    let bytes = std::fs::read(&whole).unwrap();
    let from = root_page(&whole, "outbox");
    for part in [
        "posts_search_data",
        "posts_search_idx",
        "posts_search_mixed",
    ] {
        let to = root_page(&whole, part);
        let mut odd = bytes.clone();
        odd.copy_within(from * 4096..(from + 1) * 4096, to * 4096);
        let path = dir.path().join(format!("{part}.sqlite"));
        std::fs::write(&path, odd).unwrap();
        suspect(&path);
        let (store, _) = Store::open_or_rebuild(&path).unwrap();
        for n in 0..300 {
            posts::set_cursor(store.conn(), &format!("k{n}"), &"v".repeat(300)).unwrap();
        }
        let sends = outbox::for_channel(store.conn(), "c1").unwrap();
        assert_eq!(sends.len(), 60, "{part}");
    }
}

/// What was sent also has a row among the posts, found by an index that may be
/// the damaged part.
#[test]
fn unsent_messages_stay_in_their_channel_when_an_index_of_posts_is_damaged() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    large(&path);
    let store = Store::open(&path).unwrap();
    let mine = (0..60).map(|n| matty_api::models::Post {
        id: format!("me:{n}"),
        pending_post_id: format!("me:{n}"),
        channel_id: "c1".into(),
        ..Default::default()
    });
    posts::insert_posts(store.conn(), &mine.collect::<Vec<_>>()).unwrap();
    drop(store);
    let whole = std::fs::read(&path).unwrap();
    // A leaf of the index over the ids.
    let page = whole
        .chunks(4096)
        .position(|page| page[0] == 0x0A && holds(page, b"me:9") && holds(page, b"p0"))
        .unwrap();
    spoil_page(&whole, page, &path);
    suspect(&path);
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    assert_eq!(rebuilt.unwrap().sends, 60);
    assert_eq!(count(store.conn(), "posts"), 60);
}

/// Every kind of damage inside the search index costs the index and nothing
/// else, also where a check blames the posts for it.
#[test]
fn damage_in_the_search_index_alone_keeps_the_posts() {
    let dir = tempfile::tempdir().unwrap();
    let whole = dir.path().join("whole.sqlite");
    large(&whole);
    let store = Store::open(&whole).unwrap();
    search_index::build(store.conn()).unwrap();
    drop(store);
    let bytes = std::fs::read(&whole).unwrap();
    let data = root_page(&whole, "posts_search_data");
    for part in [
        "posts_search_mixed",
        "posts_search_idx",
        "posts_search_docsize",
    ] {
        let page = root_page(&whole, part);
        for kind in 0..3 {
            let mut odd = bytes.clone();
            match kind {
                0 => odd[page * 4096..(page + 1) * 4096].fill(0xA5),
                1 => odd[page * 4096..(page + 1) * 4096].fill(0),
                // One that shares the pages of another part of it.
                _ => odd.copy_within(data * 4096..(data + 1) * 4096, page * 4096),
            }
            let path = dir.path().join(format!("{part}{kind}.sqlite"));
            std::fs::write(&path, odd).unwrap();
            suspect(&path);
            let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
            assert_eq!(rebuilt, None, "{part} {kind}");
            assert_eq!(count(store.conn(), "posts"), 300);
            search_index::build(store.conn()).unwrap();
        }
    }
}

/// The list of tables can be read and still be damaged. To write to it then,
/// as to take the search index off, could cost everything.
#[test]
fn a_flipped_bit_in_the_list_of_tables_costs_nothing_typed() {
    let dir = tempfile::tempdir().unwrap();
    let whole = dir.path().join("whole.sqlite");
    large(&whole);
    let store = Store::open(&whole).unwrap();
    search_index::build(store.conn()).unwrap();
    drop(store);
    let bytes = std::fs::read(&whole).unwrap();
    let pages: Vec<usize> = (1..bytes.len() / 4096)
        .filter(|page| {
            let page = &bytes[page * 4096..(page + 1) * 4096];
            page[0] == 0x0D && holds(page, b"CREATE ")
        })
        .collect();
    assert!(!pages.is_empty());
    let mut readable = 0;
    for page in pages {
        // What the page says of itself: where its free room and its rows are.
        for bit in 8..64 {
            let mut odd = bytes.clone();
            odd[page * 4096 + bit / 8] ^= 1 << (bit % 8);
            let path = dir.path().join("account.sqlite");
            std::fs::write(&path, odd).unwrap();
            let left = || {
                [("outbox", "pending_post_id"), ("drafts", "channel_id")]
                    .map(|(table, key)| by_number(&path, table, key).len())
            };
            let before = left();
            suspect(&path);
            for _ in 0..2 {
                let _ = Store::open_or_rebuild(&path);
            }
            assert!(left() >= before, "page {page}, bit {bit}");
            readable += usize::from(before == [60, 60]);
            matty_store::forget(&path, None).unwrap();
        }
    }
    assert!(readable > 10, "{readable}");
}

/// The other Matty can take longer over the damaged file than a locked
/// database is waited for, as on a slow disk. This one then waits on.
#[test]
fn a_slow_rebuild_elsewhere_is_waited_for() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    with_unsent(&path);
    drop_table(&path, "emoji");
    let lock = std::fs::File::create(dir.path().join("account.sqlite.rebuild-lock")).unwrap();
    lock.lock().unwrap();
    let other = std::thread::spawn(move || {
        std::thread::sleep(matty_store::BUSY_TIMEOUT + std::time::Duration::from_secs(1));
        drop(lock);
    });
    let (store, rebuilt) = Store::open_or_rebuild(&path).unwrap();
    other.join().unwrap();
    assert!(rebuilt.is_some());
    assert_eq!(outbox::for_channel(store.conn(), "c1").unwrap().len(), 1);
}
