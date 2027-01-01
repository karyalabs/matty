//! Opening a thread reads it from the server, so a thread whose replies
//! the cache never saw still shows them.

use crate::common::{self, connected, next, on, request, server, spawned, wait_for};
use matty_api::models::Channel;
use matty_api::ws::WsEvent;
use matty_sync::{ChangeSet, Command};
use serde_json::{Value, json};
use wiremock::ResponseTemplate;
use wiremock::matchers::query_param_is_missing;

fn post(id: &str, root: &str, at: i64) -> Value {
    json!({"id": id, "channel_id": "c1", "user_id": "ada", "root_id": root,
           "create_at": at, "update_at": at, "message": id})
}

/// A long thread opens on its newest page and pages back (#122): the
/// snapshot says older replies remain until the page that reaches the root.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_thread_pages_back_to_its_root() {
    let server = server().await;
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

/// A thread opened from elsewhere brings its channel, which says who may reply
/// and what its banner is, ahead of the messages.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_brings_a_channel_that_is_not_open() {
    let server = server().await;
    on(&server, "GET", "posts/root1/thread")
        .answer(json!({
            "order": ["root1"], "posts": {"root1": post("root1", "", 100)}, "has_next": false,
        }))
        .await;
    let (sync, changes) = spawned(&server);
    wait_for!(changes, ChangeSet::Sidebar { .. });
    sync.send(Command::OpenThread {
        root_id: "root1".into(),
    });
    let mut brought = false;
    loop {
        match next(&changes, |_| true).await {
            ChangeSet::Channel { channel, member } => {
                assert_eq!((channel.id.as_str(), brought), ("c1", false));
                assert!(member.is_some());
                brought = true;
            }
            ChangeSet::Thread { posts, .. } if !posts.is_empty() => break,
            _ => {}
        }
    }
    assert!(brought);

    // Someone else changes it, and then archives it.
    let changed = Channel {
        id: "c1".into(),
        team_id: "t1".into(),
        kind: "O".into(),
        header: "Ship it".into(),
        update_at: 5,
        ..Channel::default()
    };
    sync.send(Command::Event(Box::new(WsEvent::ChannelUpdated(Box::new(
        changed,
    )))));
    wait_for!(changes, ChangeSet::Channel { channel, .. } if channel.header == "Ship it");
    sync.send(Command::Event(Box::new(WsEvent::ChannelDeleted {
        channel_id: "c1".into(),
        delete_at: 50,
    })));
    wait_for!(changes, ChangeSet::Channel { channel, .. } if channel.delete_at == 50);
}

/// So does one in a channel that the user is not in, which only the server has.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_asks_for_a_channel_that_is_not_known() {
    let server = server().await;
    let mut root = post("root9", "", 100);
    root["channel_id"] = json!("c9");
    on(&server, "GET", "posts/root9/thread")
        .answer(json!({
            "order": ["root9"], "posts": {"root9": root}, "has_next": false,
        }))
        .await;
    on(&server, "GET", "channels/c9")
        .once(json!({"id": "c9", "team_id": "t1", "type": "O", "name": "c9", "delete_at": 7}))
        .await;
    let (sync, changes) = spawned(&server);
    wait_for!(changes, ChangeSet::Sidebar { .. });
    sync.send(Command::OpenThread {
        root_id: "root9".into(),
    });
    wait_for!(changes, ChangeSet::Channel { channel, .. } if channel.id == "c9" && channel.delete_at == 7);
}

/// An older page that fails says so, and asking again retries it.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_older_page_is_reported_and_retried() {
    let server = server().await;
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

/// A thread nothing is cached of says that it did not load, and opens when
/// asked for again.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_that_did_not_load_says_so() {
    let server = server().await;
    request("GET", "posts/root1/thread")
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    on(&server, "GET", "posts/root1/thread")
        .answer(json!({
            "order": ["root1"], "posts": {"root1": post("root1", "", 100)}, "has_next": false,
        }))
        .await;
    let (sync, changes) = connected(&server).await;
    let open = || {
        sync.send(Command::OpenThread {
            root_id: "root1".into(),
        });
    };
    open();
    wait_for!(changes, ChangeSet::Thread { failed: true, posts, .. } if posts.is_empty());
    open();
    wait_for!(changes, ChangeSet::Thread { failed: false, posts, .. } if posts.len() == 1);
}

/// A thread whose first message is cached, and its reply is not, says that
/// the replies did not load.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_without_its_replies_says_so() {
    let server = server().await;
    let mut root = post("root1", "", 100);
    root["reply_count"] = json!(1);
    request("GET", "posts/root1/thread")
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "order": ["root1"], "posts": {"root1": root}, "has_next": false,
        })))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    request("GET", "posts/root1/thread")
        .respond_with(ResponseTemplate::new(500))
        .mount(&server)
        .await;
    let (sync, changes) = connected(&server).await;
    let root_id = String::from("root1");
    sync.send(Command::OpenThread {
        root_id: root_id.clone(),
    });
    wait_for!(changes, ChangeSet::Thread { failed: false, posts, .. } if posts.len() == 1);
    sync.send(Command::CloseThread {
        root_id: root_id.clone(),
    });
    sync.send(Command::OpenThread { root_id });
    wait_for!(
        changes, ChangeSet::Thread { older: false, failed: true, posts, .. } if posts.len() == 1
    );
}

/// With collapsed reply threads off, a reply whose root is older than the
/// channel's window comes with that root, for the "Commented on" line
/// (#123).
#[tokio::test(flavor = "multi_thread")]
async fn replies_come_with_roots_the_window_leaves_out() {
    let server = common::server_with_config(json!({"CollapsedThreads": "default_off"})).await;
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

/// An admin turning collapsed reply threads off brings the replies the open
/// channel was fetched without.
#[tokio::test(flavor = "multi_thread")]
async fn replies_come_when_the_server_turns_collapsed_threads_off() {
    let server = common::server_with_config(json!({"CollapsedThreads": "always_on"})).await;
    let (sync, changes) = connected(&server).await;
    let mut config = common::recorded("config_client");
    config["CollapsedThreads"] = json!("disabled");
    on(&server, "GET", "config/client").instead(config).await;
    on(&server, "GET", "channels/c1/posts")
        .answer(json!({
            "order": ["r1", "root1"],
            "posts": {"root1": post("root1", "", 100), "r1": post("r1", "root1", 200)},
        }))
        .await;
    sync.send(Command::Event(Box::new(
        matty_api::ws::WsEvent::ConfigChanged(Default::default()),
    )));
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.len() == 2);
}

/// A thread about to open comes with its authors, as it will when it opens;
/// one the server doesn't answer for says nothing and opens as ever.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_about_to_open_comes_ahead() {
    let server = server().await;
    request("GET", "posts/root1/thread")
        .respond_with(ResponseTemplate::new(500))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    on(&server, "GET", "posts/root1/thread")
        .answer(json!({
            "order": ["r2", "root1"],
            "posts": {"root1": post("root1", "", 100), "r2": post("r2", "root1", 200)},
            "has_next": true,
        }))
        .await;
    let (sync, changes) = connected(&server).await;
    let prepare = || Command::PrepareThread {
        root_id: "root1".into(),
    };
    // Nothing tells when the engine has taken in the refusal, and until then
    // it does not ask again: go on until it does.
    let asked_again = async || {
        sync.send(prepare());
        common::times_asked(&server, "/thread").await > 1
    };
    assert!(common::until(asked_again).await);
    let posts = wait_for!(changes, ChangeSet::ThreadReady { posts, older: true, .. } => posts);
    assert_eq!(posts.len(), 2);
    sync.send(Command::OpenThread {
        root_id: "root1".into(),
    });
    wait_for!(changes, ChangeSet::Thread { posts, older: true, .. } if posts.len() == 2);
}
