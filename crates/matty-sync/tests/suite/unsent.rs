//! What is read while the server can't be reached: it is told with the next
//! load, and what came since stays unread.

use std::path::{Path, PathBuf};
use std::time::Duration;

use matty_api::models::{Channel, ChannelMember, Post, Team, UserThread};
use matty_model::sidebar::SidebarSection;
use matty_store::unsent::{self, Read};
use matty_store::{Store, posts, sidebar};
use matty_sync::{ChangeSet, Command, Connection};
use serde_json::{Value, json};
use wiremock::MockServer;

use crate::common::{self, ME, next, on, sent, spawned_over, until, wait_for};

const READ: &str = "channels/members/me/view";

/// A cache in which c1 has two unread messages, the newest from 2000, and the
/// thread of `root` an unread reply from 2000.
fn cache(dir: &Path) -> PathBuf {
    let path = dir.join("account.sqlite");
    let store = Store::open(&path).unwrap();
    let conn = store.conn();
    posts::set_cursor(conn, "me", ME).unwrap();
    let team = Team {
        id: "t1".into(),
        name: "one".into(),
        ..Team::default()
    };
    sidebar::upsert_teams(conn, &[team]).unwrap();
    let channel = Channel {
        id: "c1".into(),
        team_id: "t1".into(),
        kind: "O".into(),
        name: "c1".into(),
        last_post_at: 2000,
        total_msg_count: 5,
        total_msg_count_root: 5,
        ..Channel::default()
    };
    sidebar::upsert_channels(conn, &[channel]).unwrap();
    let member = ChannelMember {
        channel_id: "c1".into(),
        user_id: ME.into(),
        msg_count: 3,
        msg_count_root: 3,
        last_viewed_at: 1000,
        ..ChannelMember::default()
    };
    sidebar::upsert_channel_members(conn, &[member]).unwrap();
    let thread = UserThread {
        id: "root".into(),
        reply_count: 1,
        last_reply_at: 2000,
        last_viewed_at: 1000,
        unread_replies: 1,
        post: Post {
            id: "root".into(),
            channel_id: "c1".into(),
            create_at: 500,
            ..Post::default()
        },
        ..UserThread::default()
    };
    posts::upsert_threads(conn, "t1", &[thread]).unwrap();
    path
}

/// The server's c1, with `total` messages, the newest at `last_post_at`, read
/// up to `viewed_at`.
async fn server(last_post_at: i64, total: i64, viewed_at: i64) -> MockServer {
    let server = common::server().await;
    on(&server, "GET", "users/me/teams/t1/channels")
        .instead(
            json!([{"id": "c1", "team_id": "t1", "type": "O", "name": "c1",
            "display_name": "C1", "last_post_at": last_post_at,
            "total_msg_count": total, "total_msg_count_root": total}]),
        )
        .await;
    let member = json!({"channel_id": "c1", "user_id": ME, "msg_count": 3, "msg_count_root": 3,
        "last_viewed_at": viewed_at, "notify_props": {"mark_unread": "all"}});
    on(
        &server,
        "GET",
        format!("users/{ME}/teams/t1/channels/members"),
    )
    .instead(json!([member]))
    .await;
    on(&server, "GET", "channels/c1/members/me")
        .answer(member)
        .await;
    on(&server, "POST", READ)
        .answer(json!({"status": "OK"}))
        .await;
    server
}

fn unread(sections: &[SidebarSection]) -> i64 {
    let mut channels = sections.iter().flat_map(|section| &section.channels);
    channels
        .find(|channel| channel.id == "c1")
        .map_or(-1, |channel| channel.unreads.messages)
}

/// Runs `command` on the cache with no session, as with no network at launch.
async fn offline(path: &Path, command: Command) {
    let sync = matty_sync::spawn_at(path.to_owned(), None).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::ShowCache);
    sync.send(command);
    wait_for!(changes, ChangeSet::Failed(error) if error.action().is_some());
}

fn view() -> Command {
    Command::ViewChannel {
        channel_id: "c1".into(),
        prev_channel_id: String::new(),
    }
}

async fn resynced(changes: &async_channel::Receiver<ChangeSet>) {
    next(changes, |change| {
        matches!(change, ChangeSet::Connection(Connection::Resynced))
    })
    .await;
}

fn kept(path: &Path, what: Read) -> Vec<(String, i64)> {
    unsent::kept(Store::open(path).unwrap().conn(), what).unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_read_offline_is_read_on_the_server_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, view()).await;
    assert_eq!(kept(&path, Read::Channel), [("c1".to_owned(), 2000)]);

    let server = server(2000, 5, 1000).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    // The first sidebar with the server's counts, which still has it unread.
    next(&changes, |change| {
        matches!(change, ChangeSet::Connection(Connection::Loaded))
    })
    .await;
    assert!(until(async || !sent(&server, "POST", READ).await.is_empty()).await);
    assert_eq!(sent(&server, "POST", READ).await[0]["channel_id"], "c1");
    let conn = Store::open(&path).unwrap();
    let member = sidebar::channel_member(conn.conn(), "c1", ME)
        .unwrap()
        .unwrap();
    assert_eq!(member.msg_count, 5, "it is still read here");
    assert_eq!(kept(&path, Read::Channel), []);
}

/// The server's word is "read up to now", which would take the messages that
/// came in between, unseen.
#[tokio::test(flavor = "multi_thread")]
async fn messages_that_came_since_stay_unread() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, view()).await;

    let server = server(4000, 7, 1000).await;
    let post = |id: &str, at: i64, kind: &str| {
        json!({"id": id, "channel_id": "c1", "user_id": "u2", "create_at": at,
               "update_at": at, "type": kind, "message": id})
    };
    on(&server, "GET", "channels/c1/posts")
        .answer(json!({"order": ["new2", "new1", "join", "seen"], "posts": {
            "seen": post("seen", 2000, ""),
            "join": post("join", 2500, "system_join_channel"),
            "new1": post("new1", 3000, ""),
            "new2": post("new2", 4000, ""),
        }, "next_post_id": "", "prev_post_id": ""}))
        .await;
    let unread_from = |id: &str| format!("users/{ME}/posts/{id}/set_unread");
    on(&server, "POST", unread_from("new1"))
        .answer(
            json!({"channel_id": "c1", "user_id": ME, "team_id": "t1", "msg_count": 5,
                   "msg_count_root": 5, "last_viewed_at": 2999}),
        )
        .await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if unread(&sections) == 2);
    assert_eq!(
        sent(&server, "POST", &unread_from("new1")).await.len(),
        1,
        "unread from the first one not seen"
    );
    assert_eq!(sent(&server, "POST", READ).await, Vec::<Value>::new());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_read_further_elsewhere_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, view()).await;

    let server = server(4000, 7, 3000).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    resynced(&changes).await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(sent(&server, "POST", READ).await, Vec::<Value>::new());
    assert_eq!(sent(&server, "POST", "set_unread").await.len(), 0);
    assert_eq!(kept(&path, Read::Channel), []);
}

/// The server is known, but does not answer: the read waits as well.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_the_network_dropped_is_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = common::server_unpooled().await;
    on(&server, "GET", "users/me/teams/t1/channels")
        .instead(
            json!([{"id": "c1", "team_id": "t1", "type": "O", "name": "c1",
            "last_post_at": 2000, "total_msg_count": 5, "total_msg_count_root": 5}]),
        )
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    next(&changes, |change| {
        matches!(change, ChangeSet::Connection(Connection::Loaded))
    })
    .await;
    drop(server);
    sync.send(view());
    wait_for!(changes, ChangeSet::Failed(error) if error.action() == Some("view"));
    assert_eq!(kept(&path, Read::Channel), [("c1".to_owned(), 2000)]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_read_offline_is_read_on_the_server_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let read = Command::ReadThread {
        team_id: "t1".into(),
        root_id: "root".into(),
    };
    offline(&path, read).await;
    assert_eq!(kept(&path, Read::Thread), [("root".to_owned(), 2000)]);

    let server = server(2000, 5, 2000).await;
    let thread = |viewed_at: i64, unread: i64| {
        json!({"id": "root", "reply_count": 1, "last_reply_at": 2000,
               "last_viewed_at": viewed_at, "unread_replies": unread, "participants": [],
               "post": {"id": "root", "channel_id": "c1", "create_at": 500}})
    };
    let threads = format!("users/{ME}/teams/t1/threads");
    on(&server, "GET", threads.clone())
        .answer(json!({"total": 1, "total_unread_threads": 1, "threads": [thread(1000, 1)]}))
        .await;
    // Up to the reply that was there, not to this computer's time.
    let at = format!("{threads}/root/read/2000");
    on(&server, "PUT", at.clone()).answer(thread(2000, 0)).await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    next(&changes, |change| {
        matches!(change, ChangeSet::Connection(Connection::Loaded))
    })
    .await;
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    assert!(until(async || !sent(&server, "PUT", &at).await.is_empty()).await);
    assert_eq!(kept(&path, Read::Thread), []);
}
