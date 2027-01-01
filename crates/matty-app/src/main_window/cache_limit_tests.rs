//! Every saved server's cache keeps to the limit in Settings, also one that
//! was never on screen, and what the user has not sent yet stays.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use gpui_kit::{Entity, TestAppContext, VisualTestContext};
use matty_api::models::{Draft, Post};
use matty_store::outbox::{self, Outgoing};
use matty_store::unsent::{self, KeptDraft};
use matty_store::{Store, posts};

use super::MainWindow;
use crate::settings::{self, SavedAccount};

/// Posts in each server's one channel: 400 of 8 KB, over the limit of 1 MB.
const POSTS: i64 = 400;

/// The cache keeps this many of a channel's newest posts.
const KEPT: i64 = 200;

fn draft(root_id: &str, message: &str) -> Draft {
    Draft {
        channel_id: "town".into(),
        root_id: root_id.into(),
        message: message.into(),
        update_at: 1,
        ..Draft::default()
    }
}

/// The two drafts, one of them for a thread whose root is an old post.
fn drafts() -> [Draft; 2] {
    [draft("", "half written"), draft("p0002", "half a reply")]
}

/// A cache over the limit at `path`. Its two oldest posts are the user's
/// own, not sent: one waits and one failed. Two drafts are not saved on the
/// server either.
fn fill(path: &Path) {
    let store = Store::open(path).unwrap();
    let conn = store.conn();
    posts::set_cursor(conn, "me", "me").unwrap();
    let batch: Vec<Post> = (0..POSTS)
        .map(|i| {
            let id = format!("p{i:04}");
            Post {
                pending_post_id: if i < 2 { id.clone() } else { String::new() },
                id,
                channel_id: "town".into(),
                user_id: if i < 2 { "me" } else { "ada" }.into(),
                create_at: i + 1,
                message: "x".repeat(8_000),
                ..Post::default()
            }
        })
        .collect();
    posts::insert_posts(conn, &batch).unwrap();
    for post in &batch[..2] {
        let outgoing = Outgoing {
            pending_post_id: post.id.clone(),
            channel_id: "town".into(),
            message: post.message.clone(),
            created_at: post.create_at,
            ..Outgoing::default()
        };
        outbox::push(conn, &outgoing).unwrap();
    }
    outbox::fail(conn, "p0001", "refused").unwrap();
    for draft in drafts() {
        posts::upsert_draft(conn, &draft).unwrap();
        unsent::keep_draft(conn, &KeptDraft::new(&draft, None, None)).unwrap();
    }
}

/// Follows `servers` saved servers with full caches, none of them shown.
fn follow(
    servers: usize,
    main: &Entity<MainWindow>,
    cx: &mut VisualTestContext,
) -> (tempfile::TempDir, Vec<PathBuf>) {
    let dir = tempfile::tempdir().unwrap();
    let paths: Vec<PathBuf> = (0..servers)
        .map(|i| dir.path().join(format!("{i}.sqlite")))
        .collect();
    for (i, path) in paths.iter().enumerate() {
        fill(path);
        let account = SavedAccount {
            server: format!("http://localhost:{i}"),
            user_id: "me".into(),
            username: "me".into(),
            ..SavedAccount::default()
        };
        let sync =
            matty_sync::spawn_at(path.clone(), Some(dir.path().join(format!("{i}")))).unwrap();
        main.update(cx, |main, cx| main.follow(sync, &account, cx));
    }
    (dir, paths)
}

fn window(cx: &mut TestAppContext) -> (Entity<MainWindow>, &mut VisualTestContext) {
    cx.update(crate::test_support::init);
    cx.add_window_view(MainWindow::new)
}

fn cached(path: &Path) -> i64 {
    Store::open(path)
        .unwrap()
        .conn()
        .query_row("SELECT COUNT(*) FROM posts", [], |row| row.get(0))
        .unwrap()
}

/// Waits for each cache to be trimmed, and checks what is left in it.
fn assert_trimmed(paths: &[PathBuf]) {
    let deadline = Instant::now() + Duration::from_secs(20);
    for path in paths {
        while cached(path) == POSTS {
            assert!(Instant::now() < deadline, "{path:?} was never trimmed");
            std::thread::sleep(Duration::from_millis(20));
        }
        // The newest posts, and the two that wait to be sent.
        assert_eq!(cached(path), KEPT + 2, "{path:?}");
        let store = Store::open(path).unwrap();
        let conn = store.conn();
        for id in ["p0000", "p0001"] {
            assert!(posts::post(conn, id).unwrap().is_some(), "{id} is gone");
            let unsent = outbox::get(conn, id).unwrap();
            assert_eq!(unsent.unwrap().message.len(), 8_000, "{id}");
        }
        assert!(posts::post(conn, "p0002").unwrap().is_none());
        for draft in drafts() {
            let stored = posts::draft(conn, "town", &draft.root_id).unwrap();
            assert_eq!(stored.unwrap().message, draft.message);
        }
        assert_eq!(unsent::kept_drafts(conn).unwrap().len(), 2);
    }
}

#[gpui_kit::test]
fn a_server_never_shown_keeps_to_the_cache_limit(cx: &mut TestAppContext) {
    let (main, cx) = window(cx);
    cx.update(|_, cx| settings::change(cx, |s| s.cache_size_mb = 1));
    let (_dir, paths) = follow(2, &main, cx);
    assert_trimmed(&paths);
}

#[gpui_kit::test]
fn every_server_hears_a_new_cache_limit(cx: &mut TestAppContext) {
    let (main, cx) = window(cx);
    let (_dir, paths) = follow(2, &main, cx);
    // Under the usual limit nothing goes.
    std::thread::sleep(Duration::from_millis(300));
    assert!(paths.iter().all(|path| cached(path) == POSTS));
    cx.update(|_, cx| settings::change(cx, |s| s.cache_size_mb = 1));
    assert_trimmed(&paths);
}
