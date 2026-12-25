//! Schema, migrations and connection settings (#27).

use std::sync::{Arc, Barrier};
use std::thread;

use matty_store::{LATEST_VERSION, Store, StoreError, account_key, schema_version};
use rusqlite::{StatementStatus, params};

fn names(store: &Store, kind: &str) -> Vec<String> {
    let mut statement = store
        .conn()
        .prepare("SELECT name FROM sqlite_master WHERE type = ?1 ORDER BY name")
        .unwrap();
    statement
        .query_map([kind], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// The indexed columns of `index`, in order.
fn index_columns(store: &Store, index: &str) -> (String, Vec<String>) {
    let table: String = store
        .conn()
        .query_row(
            "SELECT tbl_name FROM sqlite_master WHERE type = 'index' AND name = ?1",
            [index],
            |row| row.get(0),
        )
        .unwrap_or_else(|_| panic!("index {index} is missing"));
    let mut statement = store
        .conn()
        .prepare("SELECT name FROM pragma_index_info(?1) ORDER BY seqno")
        .unwrap();
    let columns = statement
        .query_map([index], |row| row.get(0))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap();
    (table, columns)
}

#[test]
fn a_fresh_database_migrates_to_the_latest_version() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested").join("account.sqlite");
    let store = Store::open(&path).unwrap();
    assert!(path.exists());
    assert_eq!(schema_version(store.conn()).unwrap(), LATEST_VERSION);
    drop(store);

    // Reopening is a no-op and keeps data.
    let store = Store::open(&path).unwrap();
    store
        .conn()
        .execute(
            "INSERT INTO sync_cursors (key, value) VALUES ('k', 'v')",
            [],
        )
        .unwrap();
    drop(store);
    let store = Store::open(&path).unwrap();
    let value: String = store
        .conn()
        .query_row(
            "SELECT value FROM sync_cursors WHERE key = 'k'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(value, "v");
    assert_eq!(schema_version(store.conn()).unwrap(), LATEST_VERSION);
}

#[test]
fn migrating_from_an_empty_file_starts_at_zero() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.sqlite");
    let store = Store::open_at_version(&path, 0).unwrap();
    assert_eq!(schema_version(store.conn()).unwrap(), 0);
    assert!(!names(&store, "table").iter().any(|t| t == "posts"));
    drop(store);
    let store = Store::open(&path).unwrap();
    assert_eq!(schema_version(store.conn()).unwrap(), LATEST_VERSION);
}

/// Everything in the database, as the statements that make it, in the order
/// it was made.
fn definitions(store: &Store) -> Vec<(String, String)> {
    let mut statement = store
        .conn()
        .prepare("SELECT name, coalesce(sql, '') FROM sqlite_master ORDER BY rowid")
        .unwrap();
    statement
        .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
        .unwrap()
        .collect::<Result<_, _>>()
        .unwrap()
}

/// `migrations/schema.sql` stands in for every migration on a new database.
/// After adding a migration, run this test with `MATTY_WRITE_SCHEMA=1`.
#[test]
fn a_new_database_gets_the_schema_the_migrations_leave() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.sqlite");
    // From version 1, so the rest run one by one.
    drop(Store::open_at_version(&path, 1).unwrap());
    let migrated = definitions(&Store::open(&path).unwrap());
    if std::env::var_os("MATTY_WRITE_SCHEMA").is_some() {
        let mut schema = String::from(
            "-- What the migrations beside this file leave, for a new database.\n\
             -- Written by a test (see SCHEMA in src/migrations.rs); not edited by hand.\n",
        );
        for (name, sql) in &migrated {
            // SQLite makes its own tables, and `migrate_to` the version's.
            if !sql.is_empty() && !name.starts_with("sqlite_") && name != "schema_version" {
                schema.push_str(&format!("{sql};\n"));
            }
        }
        std::fs::write(
            concat!(env!("CARGO_MANIFEST_DIR"), "/migrations/schema.sql"),
            schema,
        )
        .unwrap();
        return;
    }
    let new = definitions(&Store::open_in_memory().unwrap());
    assert_eq!(
        new, migrated,
        "run this test again with MATTY_WRITE_SCHEMA=1 to update migrations/schema.sql"
    );
}

#[test]
fn the_planned_indexes_exist() {
    let store = Store::open_in_memory().unwrap();
    let expected = [
        (
            "posts_channel_create",
            "posts",
            vec!["channel_id", "create_at"],
        ),
        ("posts_root", "posts", vec!["root_id"]),
        ("channel_members_user", "channel_members", vec!["user_id"]),
        (
            "channel_bookmarks_channel",
            "channel_bookmarks",
            vec!["channel_id", "sort_order"],
        ),
        ("posts_pinned", "posts", vec!["channel_id"]),
    ];
    for (index, table, columns) in expected {
        let (found_table, found_columns) = index_columns(&store, index);
        assert_eq!(found_table, table, "{index}");
        assert_eq!(found_columns, columns, "{index}");
    }
}

#[test]
fn connection_settings_are_applied() {
    let dir = tempfile::tempdir().unwrap();
    let store = Store::open(&dir.path().join("a.sqlite")).unwrap();
    let conn = store.conn();
    let mode: String = conn
        .query_row("PRAGMA journal_mode", [], |row| row.get(0))
        .unwrap();
    assert_eq!(mode, "wal");
    let keys: i64 = conn
        .query_row("PRAGMA foreign_keys", [], |row| row.get(0))
        .unwrap();
    assert_eq!(keys, 1);
    let timeout: i64 = conn
        .query_row("PRAGMA busy_timeout", [], |row| row.get(0))
        .unwrap();
    assert_eq!(timeout, matty_store::BUSY_TIMEOUT.as_millis() as i64);

    // Foreign keys are enforced: a reaction needs its post.
    let orphan = conn.execute(
        "INSERT INTO reactions (post_id, user_id, emoji_name) VALUES ('nope', 'u', 'smile')",
        [],
    );
    assert!(orphan.is_err());
}

#[test]
fn a_newer_schema_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.sqlite");
    let store = Store::open(&path).unwrap();
    store
        .conn()
        .execute(
            "UPDATE schema_version SET version = ?1",
            [LATEST_VERSION + 1],
        )
        .unwrap();
    drop(store);
    match Store::open(&path) {
        Err(StoreError::TooNew { found, supported }) => {
            assert_eq!((found, supported), (LATEST_VERSION + 1, LATEST_VERSION));
        }
        other => panic!("expected TooNew, got {other:?}"),
    }
}

#[test]
fn two_threads_opening_and_writing_the_same_file_do_not_deadlock() {
    let dir = tempfile::tempdir().unwrap();
    let path = Arc::new(dir.path().join("shared.sqlite"));
    let start = Arc::new(Barrier::new(2));
    let workers: Vec<_> = (0..2)
        .map(|worker| {
            let path = Arc::clone(&path);
            let start = Arc::clone(&start);
            thread::spawn(move || {
                start.wait();
                // Both open (and migrate) a brand-new file at the same moment.
                let mut store = Store::open(&path).unwrap();
                for round in 0..50 {
                    let tx = store
                        .conn_mut()
                        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
                        .unwrap();
                    tx.execute(
                        "INSERT INTO sync_cursors (key, value) VALUES (?1, 'x')",
                        [format!("{worker}-{round}")],
                    )
                    .unwrap();
                    tx.commit().unwrap();
                }
            })
        })
        .collect();
    for worker in workers {
        worker.join().expect("worker finished without error");
    }
    let store = Store::open(&path).unwrap();
    let rows: i64 = store
        .conn()
        .query_row("SELECT COUNT(*) FROM sync_cursors", [], |row| row.get(0))
        .unwrap();
    assert_eq!(rows, 100);
    assert_eq!(schema_version(store.conn()).unwrap(), LATEST_VERSION);
}

#[test]
fn database_names_are_per_server_and_user() {
    let url = |s: &str| url::Url::parse(s).unwrap();
    assert_eq!(
        account_key(&url("https://Chat.Example.com:8065/team/"), "abc"),
        "chat.example.com_8065_team-abc"
    );
    assert_eq!(
        account_key(&url("https://chat.example.com"), "abc"),
        "chat.example.com-abc"
    );
    // Nothing that could escape the folder.
    let odd = account_key(&url("https://x.example.com/../../etc"), "../u");
    assert!(!odd.contains('/') && !odd.contains(".."), "{odd}");
}

#[test]
fn account_keys_name_the_same_files_and_refuse_odd_ones() {
    use matty_store::{is_account_key, media, path_for_key};
    let server = url::Url::parse("https://chat.example.com:8065").unwrap();
    let key = account_key(&server, "abc");
    assert_eq!(key, "chat.example.com_8065-abc");
    assert!(is_account_key(&key));
    // A saved key finds the files the account always had.
    let database = path_for_key(&key).unwrap();
    assert!(database.ends_with("Matty/accounts/chat.example.com_8065-abc.sqlite"));
    let media_dir = media::dir_for_key(&key).unwrap();
    assert!(media_dir.ends_with("Matty/media/chat.example.com_8065-abc"));
    // A hand-edited key never names a file outside Matty's folders.
    for odd in ["", "..", "../x", "a/b", "a\\b", "x..y", "é"] {
        assert!(!is_account_key(odd), "{odd:?}");
        assert_eq!(path_for_key(odd), None);
        assert_eq!(media::dir_for_key(odd), None);
    }
}

/// A cached statement is compiled once, however often it runs with new
/// values, on every kind of connection.
#[test]
fn a_cached_statement_is_not_compiled_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a.sqlite");
    let on_disk = Store::open(&path).unwrap();
    on_disk
        .conn()
        .query_row("PRAGMA wal_checkpoint(TRUNCATE)", [], |_| Ok(()))
        .unwrap();
    let snapshot = Store::open_snapshot(&std::fs::read(&path).unwrap()).unwrap();
    for store in [on_disk, snapshot, Store::open_in_memory().unwrap()] {
        for (channel, limit) in [("c1", 30), ("c2", 60), ("c1", 30)] {
            let mut statement = store
                .conn()
                .prepare_cached(
                    "SELECT id FROM posts WHERE channel_id = ?1 AND delete_at = 0
                     ORDER BY create_at DESC LIMIT ?2",
                )
                .unwrap();
            assert!(!statement.exists(params![channel, limit]).unwrap());
            let recompiled = statement.get_status(StatementStatus::RePrepare);
            assert_eq!(recompiled, 0);
        }
    }
}
