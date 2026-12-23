//! Opening a thread reads it from the server, so a thread whose replies
//! the cache never saw still shows them.

use crate::common::{self, connected, on, request, server, wait_for};
use matty_sync::{ChangeSet, Command};
use serde_json::json;
use wiremock::ResponseTemplate;
use wiremock::matchers::query_param_is_missing;

#[tokio::test(flavor = "multi_thread")]
async fn an_opened_thread_comes_from_the_server() {
    let server = server().await;
    let post = |id: &str, root: &str, at: i64, message: &str| {
        json!({"id": id, "channel_id": "c1", "user_id": "ada", "root_id": root,
               "create_at": at, "update_at": at, "message": message})
    };
    on(&server, "GET", "posts/root1/thread")
        .once(json!({
            "order": ["r1", "root1"],
            "posts": {
                "root1": post("root1", "", 100, "Plan?"),
                "r1": post("r1", "root1", 200, "Yes"),
            },
        }))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::OpenThread {
        root_id: "root1".into(),
    });
    let posts = wait_for!(
        changes, ChangeSet::Thread { posts, root_id, .. }
            if root_id == "root1" && posts.len() == 2 => posts
    );
    let messages: Vec<_> = posts.iter().map(|p| p.message.as_str()).collect();
    assert_eq!(messages, ["Plan?", "Yes"]);
}

/// A long thread opens on its newest page and pages back (#122): the
/// snapshot says older replies remain until the page that reaches the root.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_thread_pages_back_to_its_root() {
    let server = server().await;
    let post = |id: &str, root: &str, at: i64| {
        json!({"id": id, "channel_id": "c1", "user_id": "ada", "root_id": root,
               "create_at": at, "update_at": at, "message": id})
    };
    on(&server, "GET", "posts/root1/thread?direction=up&perPage=50")
        .and(query_param_is_missing("fromPost"))
        .once(json!({
            "order": ["r4", "r3", "root1"],
            "posts": {
                "root1": post("root1", "", 100),
                "r3": post("r3", "root1", 300),
                "r4": post("r4", "root1", 400),
            },
            "has_next": true,
        }))
        .await;
    on(
        &server,
        "GET",
        "posts/root1/thread?direction=up&fromPost=r3&fromCreateAt=300",
    )
    .once(json!({
        "order": ["r2", "r1", "root1"],
        "posts": {
            "root1": post("root1", "", 100),
            "r1": post("r1", "root1", 150),
            "r2": post("r2", "root1", 200),
        },
        "has_next": false,
    }))
    .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::OpenThread {
        root_id: "root1".into(),
    });
    let (posts, failed) = wait_for!(
        changes, ChangeSet::Thread { posts, failed, older: true, .. }
            if posts.len() == 3 => (posts, failed)
    );
    let ids: Vec<_> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["root1", "r3", "r4"]);
    assert!(!failed);

    sync.send(Command::LoadOlderReplies {
        root_id: "root1".into(),
    });
    let posts = wait_for!(
        changes, ChangeSet::Thread { posts, older: false, .. }
            if posts.len() == 5 => posts
    );
    let ids: Vec<_> = posts.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["root1", "r1", "r2", "r3", "r4"]);
    // At the root: nothing more to ask for.
    sync.send(Command::LoadOlderReplies {
        root_id: "root1".into(),
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
}

/// An older page that fails says so, and asking again retries it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_older_page_is_reported_and_retried() {
    let server = server().await;
    let post = |id: &str, root: &str, at: i64| {
        json!({"id": id, "channel_id": "c1", "user_id": "ada", "root_id": root,
               "create_at": at, "update_at": at, "message": id})
    };
    on(&server, "GET", "posts/root1/thread")
        .and(query_param_is_missing("fromPost"))
        .answer(json!({
            "order": ["r2", "root1"],
            "posts": {"root1": post("root1", "", 100), "r2": post("r2", "root1", 200)},
            "has_next": true,
        }))
        .await;
    request("GET", "posts/root1/thread?fromPost=r2")
        .respond_with(ResponseTemplate::new(500))
        .expect(2)
        .mount(&server)
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::OpenThread {
        root_id: "root1".into(),
    });
    wait_for!(changes, ChangeSet::Thread { older: true, .. });
    for _ in 0..2 {
        sync.send(Command::LoadOlderReplies {
            root_id: "root1".into(),
        });
        wait_for!(
            changes, ChangeSet::Thread { older: true, failed: true, posts, .. }
                if posts.len() == 2
        );
    }
}

/// With collapsed reply threads off, a reply whose root is older than the
/// channel's window comes with that root, for the "Commented on" line
/// (#123).
#[tokio::test(flavor = "multi_thread")]
async fn replies_come_with_roots_the_window_leaves_out() {
    let server = common::server_with_config(json!({"CollapsedThreads": "default_off"})).await;
    let post = |id: &str, root: &str, at: i64| {
        json!({"id": id, "channel_id": "c1", "user_id": "ada", "root_id": root,
               "create_at": at, "update_at": at, "message": id})
    };
    let mut posts = serde_json::Map::new();
    let mut order = Vec::new();
    posts.insert("old".into(), post("old", "", 1));
    for at in 10..10 + matty_sync::POSTS_WINDOW as i64 {
        let id = format!("p{at}");
        posts.insert(id.clone(), post(&id, "", at));
        order.push(id);
    }
    posts.insert("reply".into(), post("reply", "old", 1000));
    order.push("reply".into());
    order.reverse();
    on(
        &server,
        "GET",
        format!("users/{}/channels/c1/posts/unread", common::ME),
    )
    .instead(json!({"order": order, "posts": posts}))
    .await;
    let (sync, changes) = connected(&server).await;
    // The page may have landed while connecting; opening the channel again
    // publishes its snapshot once more.
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });

    let roots = wait_for!(changes, ChangeSet::ReplyRoots { roots, .. } => roots);
    let ids: Vec<_> = roots.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["old"]);
    let posts = wait_for!(changes, ChangeSet::Posts { posts, .. } => posts);
    assert!(posts.iter().all(|p| p.id != "old"));
    assert_eq!(posts.last().map(|p| p.id.as_str()), Some("reply"));
}
