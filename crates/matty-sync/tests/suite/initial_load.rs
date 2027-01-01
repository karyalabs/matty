//! Initial load into the store (#35), against a mock server.

use crate::common::{
    all, connect, fixture, get, next, ok, on, recorded, refused, request, spawned, spawned_over,
    times_asked, wait_for,
};
use crate::events::cache;
use std::path::Path;
use std::time::Duration;

use matty_model::sidebar::UnreadMode;
use matty_store::sidebar;
use matty_store::{Store, posts};
use matty_sync::{ChangeSet, Command, Connection};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer};

const ME: &str = "rm9qb436airnmmjzxy7soiff9c";

fn channel(id: &str, team: &str, total: i64) -> Value {
    json!({
        "id": id, "team_id": team, "type": "O", "name": id, "display_name": id,
        "total_msg_count": total, "total_msg_count_root": total, "last_post_at": 10
    })
}

fn member(channel: &str, read: i64, mentions: i64) -> Value {
    json!({
        "channel_id": channel, "user_id": ME, "msg_count": read, "msg_count_root": read,
        "mention_count": mentions, "mention_count_root": mentions,
        "notify_props": {"mark_unread": "all"}
    })
}

fn categories(team: &str, channels: &[&str]) -> Value {
    json!({
        "categories": [{
            "id": format!("{team}-channels"), "team_id": team, "user_id": ME,
            "type": "channels", "display_name": "Channels", "sorting": "alpha",
            "channel_ids": channels
        }],
        "order": [format!("{team}-channels")]
    })
}

/// A server with teams t1 (channels a, b) and t2 (channel c); `users/me`
/// answers after `delay`.
async fn server(delay: Duration) -> MockServer {
    server_with(delay, None).await
}

/// The same, with `first` mounted ahead of the rest so it wins.
async fn server_with(delay: Duration, first: Option<Mock>) -> MockServer {
    let server = MockServer::start().await;
    if let Some(first) = first {
        first.mount(&server).await;
    }
    for mock in [
        request("GET", "users/me").respond_with(ok(recorded("users_me")).set_delay(delay)),
        get("config/client", recorded("config_client")),
        get("license/client", recorded("license_client")),
        get(
            "users/me/preferences",
            json!([{"user_id": ME, "category": "teams_order", "name": "", "value": "t2,t1"}]),
        ),
        get(
            "users/me/teams",
            json!([
                {"id": "t1", "name": "one", "display_name": "One", "type": "O"},
                {"id": "t2", "name": "two", "display_name": "Two", "type": "O"}
            ]),
        ),
        get(
            "users/me/teams/t1/channels",
            json!([channel("a", "t1", 10), channel("b", "t1", 4)]),
        ),
        get(
            &format!("users/{ME}/teams/t1/channels/members"),
            json!([member("a", 7, 2), member("b", 4, 0)]),
        ),
        get(
            "users/me/teams/t1/channels/categories",
            categories("t1", &["a", "b"]),
        ),
        get("users/me/teams/t2/channels", json!([channel("c", "t2", 3)])),
        get(
            &format!("users/{ME}/teams/t2/channels/members"),
            json!([member("c", 0, 1)]),
        ),
        get(
            "users/me/teams/t2/channels/categories",
            categories("t2", &["c"]),
        ),
        get("emoji", json!([])),
    ] {
        mock.mount(&server).await;
    }
    server
}

/// Change sets until `stop` matches one (included), within five seconds.
async fn until(
    changes: &async_channel::Receiver<ChangeSet>,
    stop: impl Fn(&ChangeSet) -> bool,
) -> Vec<ChangeSet> {
    let mut seen = Vec::new();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let change = changes.recv().await.unwrap();
            let done = stop(&change);
            seen.push(change);
            if done {
                break;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("timed out; saw {seen:#?}"));
    seen
}

fn loaded(change: &ChangeSet) -> bool {
    matches!(change, ChangeSet::Connection(Connection::Loaded))
}

fn open(dir: &Path) -> Store {
    Store::open(&dir.join("account.sqlite")).unwrap()
}

/// The user who goes through the unread channels waits for none of them: the
/// ones the cache holds nothing of come after the load, one at a time.
#[tokio::test(flavor = "multi_thread")]
async fn unread_channels_come_before_they_open_one_at_a_time() {
    let mut newest = channel("newest", "t1", 5);
    newest["last_post_at"] = json!(20);
    let mut muted = member("muted", 0, 1);
    muted["notify_props"] = json!({"mark_unread": "mention"});
    let server = server_with(
        Duration::ZERO,
        Some(get(
            "users/me/teams/t1/channels",
            json!([
                channel("a", "t1", 10),
                channel("b", "t1", 4),
                newest,
                channel("muted", "t1", 9)
            ]),
        )),
    )
    .await;
    request("GET", format!("users/{ME}/teams/t1/channels/members"))
        .respond_with(ok(json!([
            member("a", 7, 2),
            member("b", 4, 0),
            member("newest", 1, 0),
            muted
        ])))
        .with_priority(1)
        .mount(&server)
        .await;
    let wait = Duration::from_millis(300);
    // The server refuses one, which holds up none of the others.
    request("GET", format!("users/{ME}/channels/a/posts/unread"))
        .respond_with(refused(500, "api.busy", "busy").set_delay(wait))
        .mount(&server)
        .await;
    for id in ["c", "newest"] {
        let post = json!({
            "id": format!("{id}-post"), "channel_id": id, "user_id": ME,
            "create_at": 5, "update_at": 5, "message": "hello"
        });
        let page = json!({"order": [format!("{id}-post")], "posts": {format!("{id}-post"): post}});
        request("GET", format!("users/{ME}/channels/{id}/posts/unread"))
            .respond_with(ok(page).set_delay(wait))
            .mount(&server)
            .await;
    }

    let dir = tempfile::tempdir().unwrap();
    let (sync, changes) = spawned_over(open(dir.path()), &server);
    until(&changes, loaded).await;
    let pages = async || {
        let asked = crate::common::requested(&server).await;
        let unread = asked.iter().filter(|path| path.ends_with("/posts/unread"));
        unread
            .map(|path| path.rsplit('/').nth(2).unwrap_or_default().to_owned())
            // Its posts come once, for what its mention was.
            .filter(|channel_id| channel_id != "muted")
            .collect::<Vec<_>>()
    };
    assert!(
        pages().await.len() <= 1,
        "the second waits for the first's answer"
    );
    assert!(crate::common::until(async || pages().await.len() == 3).await);
    let asked = pages().await;
    assert_eq!(asked[2], "newest", "those with a mention go first");
    assert!(asked.contains(&"a".into()) && asked.contains(&"c".into()));
    let whole = crate::common::times_asked(&server, "/channels/muted/posts/unread").await;
    assert!(whole <= 1, "a muted one waits until it opens");

    // Opening one asks for its page no more.
    sync.send(Command::OpenChannel {
        channel_id: "newest".into(),
    });
    wait_for!(
        changes, ChangeSet::Posts { channel_id, posts, .. }
            if channel_id == "newest" && posts.len() == 1
    );
    assert_eq!(pages().await.len(), 3);
}

/// Missed and waiting messages go once the account is loaded.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_list_of_emoji_does_not_hold_up_the_account() {
    let slow =
        request("GET", "emoji").respond_with(ok(json!([])).set_delay(Duration::from_secs(60)));
    let server = server_with(Duration::ZERO, Some(slow)).await;
    let dir = tempfile::tempdir().unwrap();
    let (_sync, changes) = spawned_over(open(dir.path()), &server);
    until(&changes, loaded).await;
    assert_eq!(times_asked(&server, "emoji").await, 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn loads_every_team_and_matches_the_server_unreads() {
    let server = server(Duration::ZERO).await;
    let dir = tempfile::tempdir().unwrap();
    let (sync, changes) = spawned_over(open(dir.path()), &server);
    let seen = until(&changes, loaded).await;

    assert!(matches!(
        seen[0],
        ChangeSet::Connection(Connection::Loading)
    ));
    assert!(seen.iter().any(|c| matches!(c, ChangeSet::Config(_))));
    let sidebar_a = seen
        .iter()
        .find_map(|c| match c {
            ChangeSet::Sidebar { team_id, sections } if team_id == "t1" => Some(sections.clone()),
            _ => None,
        })
        .unwrap();
    let a = sidebar_a[0].channels.iter().find(|c| c.id == "a").unwrap();
    assert_eq!((a.unreads.messages, a.unreads.mentions), (3, 2));
    let rail = all!(seen, ChangeSet::Unreads { teams } => teams.clone())
        .pop()
        .unwrap();
    let order: Vec<&str> = rail.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(order, ["t2", "t1"], "teams_order preference");
    assert_eq!(rail[1].mentions, 2);
    drop(sync);

    // The store agrees with what the server said.
    tokio::time::sleep(Duration::from_millis(100)).await;
    let store = open(dir.path());
    let conn = store.conn();
    assert_eq!(posts::cursor(conn, "me").unwrap().as_deref(), Some(ME));
    let t2 = sidebar::sidebar_snapshot(conn, "t2", ME, UnreadMode::AllPosts).unwrap();
    let c = &t2[0].channels[0];
    assert_eq!(
        (c.id.as_str(), c.unreads.messages, c.unreads.mentions),
        ("c", 3, 1)
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cache_is_published_before_the_server_answers() {
    let dir = tempfile::tempdir().unwrap();
    cache(dir.path(), ME);
    let server = server(Duration::from_secs(3)).await;
    let sync = matty_sync::spawn(open(dir.path())).unwrap();
    let changes = sync.subscribe();
    let started = std::time::Instant::now();
    sync.send(connect(&server));
    let seen = until(&changes, |c| matches!(c, ChangeSet::Unreads { .. })).await;
    assert!(
        started.elapsed() < Duration::from_secs(1),
        "{:?}",
        started.elapsed()
    );
    let cached = seen.iter().any(|c| match c {
        ChangeSet::Sidebar { team_id, sections } => {
            team_id == "t1" && sections[0].channels.iter().any(|c| c.id == "c1")
        }
        _ => false,
    });
    assert!(cached, "{seen:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn one_team_failing_does_not_stop_the_others() {
    let broken = request("GET", "users/me/teams/t2/channels").respond_with(refused(
        500,
        "app.channel.get_channels.get.app_error",
        "Unable to get the channels.",
    ));
    let server = server_with(Duration::ZERO, Some(broken)).await;
    let dir = tempfile::tempdir().unwrap();
    let (_sync, changes) = spawned_over(open(dir.path()), &server);
    let seen = until(&changes, loaded).await;

    let failed = seen.iter().any(|c| {
        matches!(c, ChangeSet::Connection(Connection::TeamFailed { team_id, .. }) if team_id == "t2")
    });
    assert!(failed, "{seen:#?}");
    let t1 = seen
        .iter()
        .any(|c| matches!(c, ChangeSet::Sidebar { team_id, .. } if team_id == "t1"));
    assert!(t1, "{seen:#?}");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_open_channel_gets_its_posts_after_the_account_loads() {
    let server = server(Duration::ZERO).await;
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/a/posts/unread"),
    )
    .answer(json!({
        "order": ["p2", "p1"],
        "posts": {
            "p1": {"id": "p1", "channel_id": "a", "user_id": ME, "create_at": 1, "message": "one"},
            "p2": {"id": "p2", "channel_id": "a", "user_id": ME, "create_at": 2, "message": "two"}
        },
        "next_post_id": "", "prev_post_id": ""
    }))
    .await;
    let dir = tempfile::tempdir().unwrap();
    let sync = matty_sync::spawn(open(dir.path())).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::OpenChannel {
        channel_id: "a".into(),
    });
    sync.send(connect(&server));
    until(&changes, |c| match c {
        ChangeSet::Posts { channel_id, posts } => channel_id == "a" && posts.len() == 2,
        _ => false,
    })
    .await;
}

/// A cached draft shows before the account is known, when a request is still
/// refused: what its files are can be asked once the account has loaded, and
/// a server that is busy says so rather than that they are gone.
#[tokio::test(flavor = "multi_thread")]
async fn a_cached_drafts_files_are_told_once_the_account_loaded() {
    let server = server_with(Duration::ZERO, None).await;
    down("files/f1/info", 1).mount(&server).await;
    on(&server, "GET", "files/f1/info")
        .answer(json!({"id": "f1", "name": "sunset.png", "size": 2048}))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = open(dir.path());
    let draft = matty_api::models::Draft {
        channel_id: "a".into(),
        file_ids: vec!["f1".into()],
        ..Default::default()
    };
    posts::upsert_draft(store.conn(), &draft).unwrap();
    drop(store);

    let ask = || matty_sync::Request::FileInfos {
        file_ids: vec!["f1".into()],
    };
    let (sync, changes) = spawned_over(open(dir.path()), &server);
    until(&changes, loaded).await;
    sync.send(ask());
    until(&changes, |change| {
        matches!(change, ChangeSet::Failed(error) if error.action() == Some("load draft files"))
    })
    .await;
    sync.send(ask());
    let files = wait_for!(changes, ChangeSet::FileInfos(files) => files);
    assert_eq!(files[0].name, "sunset.png");
}

// #1551: deleting a draft locally with sync off leaves its old copy on the server.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_draft_stays_deleted_after_restart_with_sync_off() {
    let mut config: Value = fixture("config_client");
    config["AllowSyncedDrafts"] = json!("true");
    let server = server_with(
        Duration::ZERO,
        Some(request("GET", "config/client").respond_with(ok(config))),
    )
    .await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .answer(json!([{
            "user_id": ME, "channel_id": "a", "message": "already sent", "update_at": 123
        }]))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let start = || async {
        let (_sync, changes) = spawned_over(open(dir.path()), &server);
        until(&changes, loaded).await;
    };

    // Default settings import the remote draft.
    start().await;
    let store = open(dir.path());
    assert_eq!(
        posts::draft(store.conn(), "a", "")
            .unwrap()
            .unwrap()
            .message,
        "already sent"
    );
    on(&server, "GET", "users/me/preferences")
        .instead(json!([{"user_id": ME, "category": "advanced_settings",
            "name": "sync_drafts", "value": "false"}]))
        .await;
    posts::delete_draft(store.conn(), "a", "").unwrap();
    drop(store);

    start().await;
    assert!(
        posts::draft(open(dir.path()).conn(), "a", "")
            .unwrap()
            .is_none(),
        "startup restored a discarded draft from the server"
    );
}

/// Answers `route` with a 503 the first `times` times, ahead of the rest.
fn down(route: &str, times: u64) -> Mock {
    request("GET", route)
        .respond_with(refused(503, "down", "Down for a moment."))
        .up_to_n_times(times)
}

#[tokio::test(flavor = "multi_thread")]
async fn an_account_that_did_not_load_loads_without_a_restart() {
    let server = server_with(Duration::ZERO, Some(down("users/me/preferences", 2))).await;
    let (_sync, changes) = spawned(&server);
    for _ in 0..2 {
        next(&changes, |c| {
            matches!(c, ChangeSet::Connection(Connection::Failed { .. }))
        })
        .await;
    }
    next(&changes, loaded).await;
    // Nothing loads it again after that.
    tokio::time::sleep(Duration::from_millis(500)).await;
    let asked = times_asked(&server, "/api/v4/users/me/preferences").await;
    assert_eq!(asked, 3);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_team_that_did_not_load_is_asked_for_again() {
    let server = server_with(Duration::ZERO, Some(down("users/me/teams/t1/channels", 1))).await;
    let (_sync, changes) = spawned(&server);
    next(&changes, |c| {
        matches!(c, ChangeSet::Connection(Connection::TeamFailed { team_id, .. }) if team_id == "t1")
    })
    .await;
    next(&changes, |c| {
        matches!(c, ChangeSet::Sidebar { team_id, sections }
            if team_id == "t1" && sections.iter().any(|s| !s.channels.is_empty()))
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_required_mfa_setup_comes_before_the_user_it_is_for() {
    // The app saves the user's time zone as soon as it knows them, which
    // this server refuses until multi-factor authentication is set up.
    let blocked = request("GET", "users/me/preferences").respond_with(refused(
        403,
        "api.context.mfa_required.app_error",
        "Multi-factor authentication is required on this server.",
    ));
    let server = server_with(Duration::ZERO, Some(blocked)).await;
    let (_sync, changes) = spawned(&server);
    let seen = until(
        &changes,
        |c| matches!(c, ChangeSet::Users(users) if users.iter().any(|user| user.id == ME)),
    )
    .await;
    let required = |c: &ChangeSet| matches!(c, ChangeSet::Connection(Connection::MfaRequired));
    assert!(seen.iter().any(required), "{seen:#?}");
}

/// [`server`] as Mattermost answers for every team at once: with a direct
/// message, whose person comes from `users/ids`, and an archived channel.
async fn server_together(channels: Value, members: Value) -> MockServer {
    let server = server(Duration::ZERO).await;
    for mock in [
        get("users/me/channels", channels),
        get(&format!("users/{ME}/channel_members"), members),
        request("POST", "users/ids").respond_with(ok(json!([{"id": "ada", "username": "ada"}]))),
    ] {
        mock.mount(&server).await;
    }
    server
}

fn everywhere() -> Value {
    let mut direct = channel("dm", "", 2);
    direct["type"] = "D".into();
    direct["name"] = format!("ada__{ME}").into();
    json!([
        channel("a", "t1", 10),
        channel("b", "t1", 4),
        channel("c", "t2", 3),
        direct
    ])
}

#[tokio::test(flavor = "multi_thread")]
async fn teams_load_in_one_go_with_direct_messages_once() {
    let members = json!([
        member("a", 7, 2),
        member("b", 4, 0),
        member("c", 0, 1),
        member("dm", 1, 1),
        member("archived", 1, 0)
    ]);
    let server = server_together(everywhere(), members).await;
    let dir = tempfile::tempdir().unwrap();
    let (sync, changes) = spawned_over(open(dir.path()), &server);
    until(&changes, loaded).await;
    for path in ["users/me/channels", "users/ids"] {
        assert_eq!(times_asked(&server, path).await, 1, "{path}");
    }
    for path in ["users/me/teams/t1/channels", "users/me/teams/t2/channels"] {
        assert_eq!(times_asked(&server, path).await, 0, "{path}");
    }
    drop(sync);

    tokio::time::sleep(Duration::from_millis(100)).await;
    let store = open(dir.path());
    let unread = |team: &str| -> Vec<(String, i64, i64)> {
        let sections =
            sidebar::sidebar_snapshot(store.conn(), team, ME, UnreadMode::AllPosts).unwrap();
        let mut channels: Vec<_> = (sections.iter())
            .flat_map(|section| &section.channels)
            .map(|c| (c.id.clone(), c.unreads.messages, c.unreads.mentions))
            .collect();
        channels.sort();
        channels
    };
    assert_eq!(unread("t1"), [("a".into(), 3, 2), ("b".into(), 0, 0)]);
    assert_eq!(unread("t2"), [("c".into(), 3, 1)]);
    let direct: i64 = store
        .conn()
        .query_row(
            "SELECT count(*) FROM channels ch JOIN channel_members m ON m.channel_id = ch.id
             JOIN users u ON u.id = 'ada' WHERE ch.id = 'dm'",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(direct, 1);
}

/// Each round trip that waits for another is one the sidebar waits for.
#[tokio::test(flavor = "multi_thread")]
async fn memberships_and_categories_do_not_wait_for_the_channels() {
    let slow = request("GET", "users/me/channels")
        .respond_with(ok(json!([])).set_delay(Duration::from_secs(60)));
    let server = server_with(Duration::ZERO, Some(slow)).await;
    let members = format!("users/{ME}/channel_members");
    get(&members, json!([])).mount(&server).await;
    let (_sync, _changes) = spawned(&server);
    for path in [
        &members,
        "users/me/teams/t1/channels/categories",
        "users/me/teams/t2/channels/categories",
    ] {
        let asked = crate::common::until(async || times_asked(&server, path).await == 1).await;
        assert!(asked, "{path}");
    }
}

/// The user left a channel between two pages, so a membership moved to the
/// page before and was missed.
#[tokio::test(flavor = "multi_thread")]
async fn a_missed_membership_loads_the_teams_one_by_one() {
    let members = json!([member("a", 7, 2), member("c", 0, 1), member("dm", 1, 1)]);
    let server = server_together(everywhere(), members).await;
    let dir = tempfile::tempdir().unwrap();
    let (_sync, changes) = spawned_over(open(dir.path()), &server);
    until(&changes, loaded).await;
    for team in ["t1", "t2"] {
        let path = format!("users/me/teams/{team}/channels");
        assert_eq!(times_asked(&server, &path).await, 1, "{path}");
    }
}

/// The teams' answer and the events of new posts cross. Each post counts
/// once, whichever of the two brings it first.
#[tokio::test(flavor = "multi_thread")]
async fn a_post_counts_once_when_its_event_crosses_the_first_load() {
    let total = |id: &str, total: i64, last: i64| {
        json!({
            "id": id, "team_id": "t1", "type": "O", "name": id, "display_name": id,
            "total_msg_count": total, "total_msg_count_root": total, "last_post_at": last
        })
    };
    // By the answer, `a` has the post made at 20 and `b` lacks its own.
    let server = server_with(
        Duration::ZERO,
        Some(
            request("GET", "users/me/teams/t1/channels").respond_with(
                ok(json!([total("a", 11, 20), total("b", 4, 10)]))
                    .set_delay(Duration::from_millis(600)),
            ),
        ),
    )
    .await;
    for (id, count, last) in [("a", 11, 20), ("b", 4, 10)] {
        // The server's copy of a channel can be older than its posts.
        get(&format!("channels/{id}"), total(id, count, last))
            .mount(&server)
            .await;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let store = Store::open(&path).unwrap();
    for (id, count) in [("a", 10), ("b", 4)] {
        let cached: matty_api::models::Channel =
            serde_json::from_value(total(id, count, 10)).unwrap();
        sidebar::upsert_channels(store.conn(), &[cached]).unwrap();
    }
    let (sync, changes) = spawned_over(store, &server);
    let event = |id: &str, channel: &str, at: i64| {
        crate::events::posted(crate::events::post(id, channel, "", "u2", at), &[])
    };
    // While the answer is on its way.
    tokio::time::sleep(Duration::from_millis(300)).await;
    sync.send(event("b1", "b", 20));
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
    tokio::time::sleep(Duration::from_millis(300)).await;
    // After it: one it holds and one it doesn't.
    sync.send(event("a1", "a", 20));
    sync.send(event("a2", "a", 30));
    tokio::time::sleep(Duration::from_millis(500)).await;
    let store = Store::open(&path).unwrap();
    let count = |id: &str| {
        let channel = sidebar::channel(store.conn(), id).unwrap().unwrap();
        (channel.total_msg_count, channel.total_msg_count_root)
    };
    assert_eq!(count("a"), (12, 12), "the post the answer held, once");
    assert_eq!(count("b"), (5, 5), "the post the answer lacked");
    drop(sync);
}

/// My send is confirmed while the teams' older answer is on its way; its
/// own event comes after that answer.
#[tokio::test(flavor = "multi_thread")]
async fn my_own_send_stays_read_while_the_teams_load() {
    let b = json!({"id": "b", "team_id": "t1", "type": "O", "name": "b", "display_name": "b",
        "total_msg_count": 4, "total_msg_count_root": 4, "last_post_at": 10});
    let mine = json!({"channel_id": "b", "user_id": ME, "msg_count": 4, "msg_count_root": 4,
        "last_viewed_at": 10, "last_update_at": 10, "notify_props": {"mark_unread": "all"}});
    // Both answers are from before the send: the same as the cache.
    let server = server_with(
        Duration::ZERO,
        Some(
            request("GET", "users/me/teams/t1/channels")
                .respond_with(ok(json!([b])).set_delay(Duration::from_millis(1200))),
        ),
    )
    .await;
    Mock::given(wiremock::matchers::method("GET"))
        .and(wiremock::matchers::path(format!(
            "/api/v4/users/{ME}/teams/t1/channels/members"
        )))
        .respond_with(ok(json!([mine])))
        .with_priority(1)
        .mount(&server)
        .await;
    let sent = matty_api::models::Post {
        pending_post_id: "me:1".into(),
        ..crate::events::post("p", "b", "", ME, 20)
    };
    request("POST", "posts")
        .respond_with(ok(json!(sent)))
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let store = Store::open(&path).unwrap();
    sidebar::upsert_channels(store.conn(), &[serde_json::from_value(b).unwrap()]).unwrap();
    sidebar::upsert_channel_members(store.conn(), &[serde_json::from_value(mine).unwrap()])
        .unwrap();
    posts::set_cursor(store.conn(), "me", ME).unwrap();
    let (sync, changes) = spawned_over(store, &server);
    tokio::time::sleep(Duration::from_millis(300)).await;
    sync.send(Command::SendPost {
        pending_post_id: "me:1".into(),
        channel_id: "b".into(),
        root_id: String::new(),
        message: "post p".into(),
        file_ids: Vec::new(),
        local_files: Vec::new(),
        props: Default::default(),
        kind: String::new(),
        priority: None,
    });
    let unread = || {
        let store = Store::open(&path).unwrap();
        let c = sidebar::channel(store.conn(), "b").unwrap().unwrap();
        let m = sidebar::channel_member(store.conn(), "b", ME)
            .unwrap()
            .unwrap();
        c.total_msg_count - m.msg_count
    };
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
    sync.send(crate::events::posted(sent, &[]));
    tokio::time::sleep(Duration::from_millis(800)).await;
    assert_eq!(unread(), 0, "only my own post is new");
    drop(sync);
}
