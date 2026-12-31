//! What is read while the server can't be reached: it is told with the next
//! load, and what came since stays unread.

use std::path::{Path, PathBuf};
use std::time::Duration;

use matty_api::models::{Channel, ChannelMember, Post, Team, UserThread};
use matty_api::ws::{ThreadReadChanged, WsEvent};
use matty_model::sidebar::SidebarSection;
use matty_store::unsent::{self, Read};
use matty_store::{Store, posts, sidebar};
use matty_sync::{ChangeSet, Command, CommandError, Connection};
use serde_json::{Value, json};
use wiremock::{MockServer, ResponseTemplate};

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

/// [`server`], where two messages came after 2000.
async fn server_with_news(viewed_at: i64) -> MockServer {
    let server = server(4000, 7, viewed_at).await;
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
    on(&server, "POST", format!("users/{ME}/posts/new1/set_unread"))
        .answer(
            json!({"channel_id": "c1", "user_id": ME, "team_id": "t1", "msg_count": 5,
                   "msg_count_root": 5, "last_viewed_at": 2999}),
        )
        .await;
    server
}

/// What the server was told about c1, once everything asked for is done.
async fn told(server: &MockServer) -> Vec<String> {
    tokio::time::sleep(Duration::from_millis(300)).await;
    let mut asked = common::requested(server).await;
    asked.retain(|path| path.ends_with(READ) || path.ends_with("set_unread"));
    asked
}

fn thread(viewed_at: i64, unread: i64) -> Value {
    json!({"id": "root", "reply_count": 1, "last_reply_at": 2000,
           "last_viewed_at": viewed_at, "unread_replies": unread, "participants": [],
           "post": {"id": "root", "channel_id": "c1", "create_at": 500}})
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

    let server = server_with_news(1000).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if unread(&sections) == 2);
    assert_eq!(
        sent(&server, "POST", "posts/new1/set_unread").await.len(),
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

    let server = server_with_news(3000).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    resynced(&changes).await;
    assert_eq!(told(&server).await, Vec::<String>::new());
    assert_eq!(kept(&path, Read::Channel), []);
}

/// Read on another device between the load and the write.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_read_elsewhere_during_the_load_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, view()).await;

    let server = server_with_news(1000).await;
    on(&server, "GET", "channels/c1/members/me")
        .instead(json!({"channel_id": "c1", "user_id": ME, "last_viewed_at": 4000}))
        .await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    resynced(&changes).await;
    assert!(until(async || common::asked(&server, "channels/c1/members/me").await).await);
    assert_eq!(told(&server).await, Vec::<String>::new());
}

/// The one on screen is read as it catches up. Until then the read is kept.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_on_screen_is_not_marked_unread() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, view()).await;

    let server = server_with_news(1000).await;
    let (sync, changes) = common::opened_over(Store::open(&path).unwrap(), &server);
    resynced(&changes).await;
    assert_eq!(told(&server).await, Vec::<String>::new());
    assert_eq!(kept(&path, Read::Channel), [("c1".to_owned(), 2000)]);
    sync.send(view());
    assert!(until(async || !sent(&server, "POST", READ).await.is_empty()).await);
    assert_eq!(kept(&path, Read::Channel), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_channel_marked_unread_after_the_read_stays_unread() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, view()).await;
    let mark = Command::MarkChannelUnread {
        channel_id: "c1".into(),
        after_ms: 1000,
    };
    offline(&path, mark).await;

    let server = server(2000, 5, 1000).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    resynced(&changes).await;
    assert_eq!(told(&server).await, Vec::<String>::new());
}

/// As a proxy answers while Mattermost restarts. A refusal is final.
#[tokio::test(flavor = "multi_thread")]
async fn a_read_waits_for_a_server_that_restarts_but_not_for_one_that_refuses() {
    for (status, left) in [(503, vec![("c1".to_owned(), 2000)]), (403, vec![])] {
        let dir = tempfile::tempdir().unwrap();
        let path = cache(dir.path());
        offline(&path, view()).await;
        let server = server(2000, 5, 1000).await;
        on(&server, "POST", READ)
            .instead(ResponseTemplate::new(status))
            .await;
        let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Failed(error) if error.action() == Some("view"));
        assert_eq!(kept(&path, Read::Channel), left, "{status}");
    }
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
    let threads = format!("users/{ME}/teams/t1/threads");
    on(&server, "GET", threads.clone())
        .answer(json!({"total": 1, "total_unread_threads": 1, "threads": [thread(1000, 1)]}))
        .await;
    // Just past the reply that was there, so a mention in it no longer
    // counts, and not to this computer's time.
    let at = format!("{threads}/root/read/2001");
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

#[tokio::test(flavor = "multi_thread")]
async fn threads_all_marked_read_offline_are_read_on_the_server_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let all = Command::ReadAllThreads {
        team_id: "t1".into(),
    };
    {
        let sync = matty_sync::spawn_at(path.clone(), None).unwrap();
        let changes = sync.subscribe();
        sync.send(all);
        assert!(until(async || !kept(&path, Read::Thread).is_empty()).await);
        // It lasts, so no notice says that it did not work.
        tokio::time::sleep(Duration::from_millis(100)).await;
        while let Ok(change) = changes.try_recv() {
            assert!(!matches!(change, ChangeSet::Failed(_)), "{change:?}");
        }
    }
    assert_eq!(kept(&path, Read::Thread), [("root".to_owned(), 2000)]);

    let server = server(2000, 5, 2000).await;
    let threads = format!("users/{ME}/teams/t1/threads");
    on(&server, "GET", threads.clone())
        .answer(json!({"total": 1, "total_unread_threads": 1, "threads": [thread(1000, 1)]}))
        .await;
    // Each up to the reply that was there, so one that came since stays.
    let at = format!("{threads}/root/read/2001");
    on(&server, "PUT", at.clone()).answer(thread(2000, 0)).await;
    let (sync, _changes) = spawned_over(Store::open(&path).unwrap(), &server);
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    assert!(until(async || !sent(&server, "PUT", &at).await.is_empty()).await);
    let everything = format!("{threads}/read");
    assert_eq!(sent(&server, "PUT", &everything).await.len(), 0);
    assert_eq!(kept(&path, Read::Thread), []);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_thread_read_further_elsewhere_is_left_alone() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let read = Command::ReadThread {
        team_id: "t1".into(),
        root_id: "root".into(),
    };
    offline(&path, read).await;

    let server = server(2000, 5, 2000).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/threads"))
        .answer(json!({"total": 1, "total_unread_threads": 0, "threads": [thread(3000, 0)]}))
        .await;
    let (sync, _changes) = spawned_over(Store::open(&path).unwrap(), &server);
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    assert!(until(async || kept(&path, Read::Thread).is_empty()).await);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(sent(&server, "PUT", "read/2001").await.len(), 0);
}

/// The read is still on its way, and will fail, when the user marks the
/// thread unread: that is the last word.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_marked_unread_before_the_read_failed_stays_unread() {
    let team_id = || "t1".to_owned();
    let root_id = || "root".to_owned();
    for read in [
        Command::ReadAllThreads { team_id: team_id() },
        Command::ReadThread {
            team_id: team_id(),
            root_id: root_id(),
        },
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = cache(dir.path());
        let server = server(2000, 5, 2000).await;
        let threads = format!("users/{ME}/teams/t1/threads");
        on(&server, "PUT", format!("{threads}/root/read/1999"))
            .answer(thread(1999, 1))
            .await;
        wiremock::Mock::given(wiremock::matchers::method("PUT"))
            .and(wiremock::matchers::path_regex("/threads/.*read"))
            .respond_with(ResponseTemplate::new(503).set_delay(Duration::from_millis(300)))
            .mount(&server)
            .await;
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        next(&changes, |change| {
            matches!(change, ChangeSet::Connection(Connection::Loaded))
        })
        .await;
        sync.send(read);
        sync.send(Command::UnreadThread {
            team_id: team_id(),
            root_id: root_id(),
        });
        let unread = async || !sent(&server, "PUT", "root/read/1999").await.is_empty();
        assert!(until(unread).await);
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(kept(&path, Read::Thread), []);
    }
}

/// The phone reads the thread further, and this computer hears of it before
/// it could tell its own read: telling it would take the phone's back.
#[tokio::test(flavor = "multi_thread")]
async fn a_kept_read_goes_when_another_device_read_further() {
    let updated = WsEvent::ThreadUpdated {
        thread: Box::new(serde_json::from_value(thread(5000, 0)).unwrap()),
    };
    let read = |thread_id: &str, team_id: &str, channel_id: &str| {
        WsEvent::ThreadReadChanged(ThreadReadChanged {
            thread_id: thread_id.into(),
            team_id: team_id.into(),
            channel_id: channel_id.into(),
            timestamp: 5000,
            ..ThreadReadChanged::default()
        })
    };
    let older = WsEvent::ThreadUpdated {
        thread: Box::new(serde_json::from_value(thread(1000, 1)).unwrap()),
    };
    for (event, stays) in [
        (updated, false),
        (read("root", "", ""), false),
        (read("", "t1", ""), false),
        (read("", "", "c1"), false),
        (read("other", "", ""), true),
        (read("", "t2", ""), true),
        (read("", "", "c2"), true),
        (older, true),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = cache(dir.path());
        let case = format!("{event:?}");
        let sync = matty_sync::spawn_at(path.clone(), None).unwrap();
        sync.send(Command::ReadThread {
            team_id: "t1".into(),
            root_id: "root".into(),
        });
        assert!(until(async || !kept(&path, Read::Thread).is_empty()).await);
        sync.send(Command::Event(Box::new(event)));
        // Kept after the event was applied.
        sync.send(view());
        assert!(until(async || !kept(&path, Read::Channel).is_empty()).await);
        assert_eq!(!kept(&path, Read::Thread).is_empty(), stays, "{case}");
    }
}

/// Up to where is not known of a thread that is not listed yet, and with
/// nothing to keep the user hears that "Mark all as read" did not work.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_not_listed_is_not_kept() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let store = Store::open(&path).unwrap();
    store.conn().execute("DELETE FROM threads", []).unwrap();
    drop(store);
    let sync = matty_sync::spawn_at(path.clone(), None).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::ReadThread {
        team_id: "t1".into(),
        root_id: "root".into(),
    });
    sync.send(Command::ReadAllThreads {
        team_id: "t1".into(),
    });
    next(&changes, |change| {
        let failed = "mark threads read";
        matches!(change, ChangeSet::Failed(CommandError::Offline { action }) if *action == failed)
    })
    .await;
    assert_eq!(kept(&path, Read::Thread), []);
}

/// The Threads list was asked for before the user read or marked a thread,
/// and answers after: what it says of that thread is out of date.
#[tokio::test(flavor = "multi_thread")]
async fn a_slow_threads_list_does_not_undo_what_was_read_since() {
    let team_id = || "t1".to_owned();
    let root_id = || "root".to_owned();
    let one = Command::ReadThread {
        team_id: team_id(),
        root_id: root_id(),
    };
    let news = Command::ReadThread {
        team_id: team_id(),
        root_id: root_id(),
    };
    let all = Command::ReadAllThreads { team_id: team_id() };
    let unfollow = Command::FollowThread {
        team_id: team_id(),
        root_id: root_id(),
        follow: false,
    };
    let all_news = Command::ReadAllThreads { team_id: team_id() };
    // Whether the list has a reply that is not here, and is unread after. When
    // all were marked read, the server had it by then.
    for (case, command, newer, stays) in [
        ("one", one, false, false),
        ("all", all, false, false),
        ("unfollow", unfollow, false, false),
        ("news", news, true, true),
        ("all news", all_news, true, false),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = cache(dir.path());
        let server = server(2000, 5, 2000).await;
        let threads = format!("users/{ME}/teams/t1/threads");
        let mut listed = thread(1000, 1);
        if newer {
            listed["last_reply_at"] = json!(4000);
        }
        let list = json!({"total": 1, "total_unread_threads": 1, "threads": [listed]});
        on(&server, "GET", threads.clone())
            .answer(common::ok(list).set_delay(Duration::from_millis(800)))
            .await;
        wiremock::Mock::given(wiremock::matchers::method("PUT"))
            .and(wiremock::matchers::path_regex("/threads/root/read"))
            .respond_with(common::ok(thread(3000, 0)))
            .mount(&server)
            .await;
        on(&server, "PUT", format!("{threads}/read"))
            .answer(json!({"status": "OK"}))
            .await;
        on(&server, "DELETE", format!("{threads}/root/following"))
            .answer(json!({"status": "OK"}))
            .await;
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        next(&changes, |change| {
            matches!(change, ChangeSet::Connection(Connection::Loaded))
        })
        .await;
        sync.send(Command::OpenThreadList { team_id: team_id() });
        assert!(until(async || !sent(&server, "GET", "teams/t1/threads").await.is_empty()).await);
        sync.send(command);
        let told = async || {
            let asked = common::requested(&server).await;
            let told = |one: &String| one.contains("/read") || one.ends_with("/following");
            asked.iter().any(told)
        };
        assert!(until(told).await);
        tokio::time::sleep(Duration::from_millis(1200)).await;
        let store = Store::open(&path).unwrap();
        let unread = posts::unread_team_threads(store.conn(), "t1").unwrap();
        assert_eq!(unread.is_empty(), !stays, "{case}");
    }
}

/// The thread is unfollowed while the server still answers that it was read.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_answer_to_a_read_does_not_follow_the_thread_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = server(2000, 5, 2000).await;
    wiremock::Mock::given(wiremock::matchers::method("PUT"))
        .and(wiremock::matchers::path_regex("/threads/root/read"))
        .respond_with(common::ok(thread(3000, 0)).set_delay(Duration::from_millis(400)))
        .mount(&server)
        .await;
    let unfollowed = format!("users/{ME}/teams/t1/threads/root/following");
    on(&server, "DELETE", unfollowed.clone())
        .answer(json!({"status": "OK"}))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    next(&changes, |change| {
        matches!(change, ChangeSet::Connection(Connection::Loaded))
    })
    .await;
    sync.send(Command::ReadThread {
        team_id: "t1".into(),
        root_id: "root".into(),
    });
    sync.send(Command::FollowThread {
        team_id: "t1".into(),
        root_id: "root".into(),
        follow: false,
    });
    // It goes once the read is answered.
    let gone = async || !sent(&server, "DELETE", &unfollowed).await.is_empty();
    assert!(until(gone).await);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let store = Store::open(&path).unwrap();
    let listed = posts::threads(store.conn(), "t1", false, 10).unwrap();
    assert!(listed.is_empty());
}
