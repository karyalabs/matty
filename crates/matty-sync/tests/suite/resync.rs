//! Resync and backfill after missed events (#37), against a mock server.

use crate::common::{self, ME, ok, on, request, spawned_over, wait_for};
use std::path::{Path, PathBuf};
use std::time::Duration;

use matty_api::models::Post;
use matty_store::outbox::{self, Outgoing};
use matty_store::posts::{self, Window};
use matty_store::{Store, sidebar};
use matty_sync::{ChangeSet, Command, Connection};
use serde_json::{Value, json};
use wiremock::{MockServer, ResponseTemplate};

const HOUR: i64 = 60 * 60 * 1000;

fn post_json(id: &str, at: i64, delete_at: i64) -> Value {
    json!({
        "id": id, "channel_id": "c1", "user_id": "u2", "create_at": at,
        "update_at": at.max(delete_at), "delete_at": delete_at, "message": format!("post {id}")
    })
}

fn list(posts: &[Value]) -> Value {
    let order: Vec<&str> = posts.iter().map(|p| p["id"].as_str().unwrap()).collect();
    let by_id: serde_json::Map<String, Value> = posts
        .iter()
        .map(|p| (p["id"].as_str().unwrap().to_owned(), p.clone()))
        .collect();
    json!({"order": order, "posts": by_id, "next_post_id": "", "prev_post_id": ""})
}

/// Team t1 with channel c1, whose newest post on the server is at
/// `last_post_at`.
async fn server(last_post_at: i64) -> MockServer {
    let server = common::server().await;
    on(&server, "GET", "users/me/teams/t1/channels")
        .instead(
            json!([{"id": "c1", "team_id": "t1", "type": "O", "name": "c1",
                "display_name": "C1", "last_post_at": last_post_at,
                "total_msg_count": 3, "total_msg_count_root": 3}]),
        )
        .await;
    let members = format!("users/{ME}/teams/t1/channels/members");
    on(&server, "GET", members)
        .instead(
            json!([{"channel_id": "c1", "user_id": ME, "msg_count": 3, "msg_count_root": 3,
                    "notify_props": {"mark_unread": "all"}}]),
        )
        .await;
    server
}

/// A cache holding c1's posts p1 and p2, read up to 2000. Its catch-up asks
/// from 1: ten seconds earlier, but above 0.
fn cache(dir: &Path) -> PathBuf {
    let path = dir.join("account.sqlite");
    let store = Store::open(&path).unwrap();
    let post = |id: &str, at: i64| Post {
        id: id.into(),
        channel_id: "c1".into(),
        user_id: "u2".into(),
        create_at: at,
        update_at: at,
        message: format!("post {id}"),
        ..Post::default()
    };
    posts::insert_posts(store.conn(), &[post("p1", 1000), post("p2", 2000)]).unwrap();
    posts::set_cursor(store.conn(), &posts::channel_since_key("c1"), "2000").unwrap();
    posts::set_cursor(store.conn(), "me", ME).unwrap();
    path
}

/// Connects and waits for the catch-up a cache from an earlier run gets
/// once the load ends: posts deleted or edited while Matty was closed
/// reach no event and no latest page.
async fn resync(server: &MockServer, path: &Path) -> Store {
    resync_with(server, path, None).await
}

/// [`resync`] with `command` sent as the app starts.
async fn resync_with(server: &MockServer, path: &Path, command: Option<Command>) -> Store {
    let (sync, changes) = spawned_over(Store::open(path).unwrap(), server);
    if let Some(command) = command {
        sync.send(command);
    }
    wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
    wait_for!(changes, ChangeSet::Connection(Connection::Resynced));
    drop(sync);
    tokio::time::sleep(Duration::from_millis(100)).await;
    Store::open(path).unwrap()
}

fn window(store: &Store) -> Vec<String> {
    posts::posts_window(store.conn(), "c1", Window::Latest, 100, false)
        .unwrap()
        .into_iter()
        .map(|p| p.id)
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn since_adds_new_posts_and_marks_deletes() {
    let server = server(4000).await;
    on(&server, "GET", "channels/c1/posts?since=1")
        .once(ok(list(&[
            post_json("p3", 4000, 0),
            post_json("p2", 2000, 4500),
        ])))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = resync(&server, &cache(dir.path())).await;
    assert_eq!(window(&store), ["p1", "p3"]);
    assert_eq!(
        posts::post(store.conn(), "p2").unwrap().unwrap().delete_at,
        4500
    );
    let cursor = posts::cursor(store.conn(), &posts::channel_since_key("c1")).unwrap();
    assert_eq!(cursor.as_deref(), Some("4500"));
    // The membership was refreshed too.
    assert!(
        sidebar::channel_member(store.conn(), "c1", ME)
            .unwrap()
            .is_some()
    );
    server.verify().await;
}

/// A fork, or a proxy that writes the JSON again, sends nulls and floats
/// where Mattermost sends none: what was missed is merged all the same.
#[tokio::test(flavor = "multi_thread")]
async fn nulls_and_floats_in_what_was_missed_are_merged() {
    let server = server(4000).await;
    let mut nulls = post_json("p3", 4000, 0);
    nulls["props"] = Value::Null;
    nulls["metadata"] = Value::Null;
    nulls["root_id"] = Value::Null;
    nulls["edit_at"] = json!(0.0);
    on(&server, "GET", "channels/c1/posts?since=1")
        .once(ok(list(&[nulls, post_json("p2", 2000, 4500)])))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = resync(&server, &cache(dir.path())).await;
    assert_eq!(window(&store), ["p1", "p3"]);
    assert_eq!(
        posts::post(store.conn(), "p2").unwrap().unwrap().delete_at,
        4500
    );
    server.verify().await;
}

/// One post of what was missed does not decode. It may be a delete: merged
/// without it, the deleted post would stay, and the cursor would pass it.
/// The latest page replaces the cache instead, and the rest is not lost.
#[tokio::test(flavor = "multi_thread")]
async fn one_odd_post_in_what_was_missed_reloads_the_channel() {
    let server = server(4000).await;
    let mut odd = post_json("p2", 2000, 4500);
    odd["update_at"] = json!("lately");
    for since in [1, 2000] {
        let path = format!("channels/c1/posts?since={since}");
        on(&server, "GET", path)
            .once(ok(list(&[post_json("p3", 4000, 0), odd.clone()])))
            .await;
    }
    on(&server, "GET", "channels/c1/posts?per_page=60")
        .once(ok(list(&[post_json("p3", 4000, 0)])))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = resync(&server, &cache(dir.path())).await;
    assert_eq!(window(&store), ["p3"], "the deleted post is not shown");
    let cursor = posts::cursor(store.conn(), &posts::channel_since_key("c1")).unwrap();
    assert_eq!(
        cursor.as_deref(),
        Some("4000"),
        "and is not asked for again"
    );
    server.verify().await;
}

/// The channel left open last time loads its latest page before the
/// catch-up. A post deleted while Matty was closed that is older than the
/// page is only in the catch-up's answer, so the page must not move where
/// that starts.
#[tokio::test(flavor = "multi_thread")]
async fn opening_a_channel_first_does_not_hide_what_was_deleted_while_closed() {
    let server = server(4000).await;
    // The rest of the account comes after the open channel, as on a real
    // server.
    on(&server, "GET", "emoji")
        .instead(ok(json!([])).set_delay(Duration::from_millis(300)))
        .await;
    let unread = format!("users/{ME}/channels/c1/posts/unread");
    on(&server, "GET", unread)
        .instead(list(&[post_json("p3", 4000, 0)]))
        .await;
    on(&server, "GET", "channels/c1/posts?since=1")
        .once(ok(list(&[
            post_json("p3", 4000, 0),
            post_json("p1", 1000, 3000),
        ])))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let open = Command::OpenChannel {
        channel_id: "c1".into(),
    };
    let store = resync_with(&server, &cache(dir.path()), Some(open)).await;
    assert_eq!(window(&store), ["p2", "p3"]);
    server.verify().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_huge_since_response_reloads_the_channel_instead() {
    let server = server(4000).await;
    let big: Vec<Value> = (0..30)
        .map(|i| {
            let mut post = post_json(&format!("big{i}"), 3000 + i, 0);
            post["message"] = json!("x".repeat(80_000));
            post
        })
        .collect();
    for since in [1, 2000] {
        let path = format!("channels/c1/posts?since={since}");
        on(&server, "GET", path).once(ok(list(&big))).await;
    }
    on(&server, "GET", "channels/c1/posts?per_page=60")
        .once(ok(list(&[post_json("p9", 4000, 0)])))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = resync(&server, &cache(dir.path())).await;
    assert_eq!(window(&store), ["p9"]);
    server.verify().await;
}

/// Mattermost says that every thread has no replies unless it is asked with
/// `skipFetchThreads`. What it says replaces the stored count, and a message
/// loses its "2 replies" line.
#[tokio::test(flavor = "multi_thread")]
async fn catching_up_keeps_a_threads_reply_count() {
    let root = |replies: i64| {
        let mut post = post_json("p2", 2000, 0);
        post["update_at"] = json!(4000);
        post["reply_count"] = json!(replies);
        list(&[post])
    };
    // An answer for the changes since the cursor, then one too long to merge,
    // where the latest page takes its place.
    for too_long in [false, true] {
        let server = server(4000).await;
        for (query, page) in [
            ("since=1", false),
            ("since=2000", false),
            ("per_page=60", true),
        ] {
            let path = format!("channels/c1/posts?{query}");
            let mut counted = root(2);
            if too_long && !page {
                counted["posts"]["p2"]["message"] = json!("x".repeat(3_000_000));
            }
            on(&server, "GET", format!("{path}&skipFetchThreads=true"))
                .instead(counted)
                .await;
            on(&server, "GET", &path).instead(root(0)).await;
        }
        let dir = tempfile::tempdir().unwrap();
        let store = resync(&server, &cache(dir.path())).await;
        let root = posts::post(store.conn(), "p2").unwrap().unwrap();
        assert_eq!(root.reply_count, 2);
    }
}

/// A failed send in c1's cache: its optimistic row at 2500 and its outbox
/// entry, waiting for Retry.
fn failed_send(path: &Path) {
    let store = Store::open(path).unwrap();
    let outgoing = Outgoing {
        pending_post_id: "me:9".into(),
        channel_id: "c1".into(),
        message: "not sent".into(),
        created_at: 2500,
        attempts: 1,
        last_error: Some("Bad post.".into()),
        ..Outgoing::default()
    };
    outbox::push(store.conn(), &outgoing).unwrap();
    let row = Post {
        id: "me:9".into(),
        pending_post_id: "me:9".into(),
        channel_id: "c1".into(),
        user_id: ME.into(),
        message: "not sent".into(),
        create_at: 2500,
        ..Post::default()
    };
    posts::insert_posts(store.conn(), &[row]).unwrap();
}

/// Fifty posts written during the gap land once each, in order after the
/// cached ones, with the gap's edit and reaction; the failed send stays
/// failed and is not sent (#164).
#[tokio::test(flavor = "multi_thread")]
async fn a_backfill_adds_the_gap_and_leaves_a_failed_send_alone() {
    let server = server(10_000).await;
    let mut changed: Vec<Value> = (0..50)
        .map(|i| post_json(&format!("gap{i:02}"), 2100 + i * 100, 0))
        .collect();
    let mut edited = post_json("p1", 1000, 0);
    edited["message"] = json!("post p1, edited");
    edited["edit_at"] = json!(3000);
    edited["update_at"] = json!(3000);
    changed.push(edited);
    let mut reacted = post_json("p2", 2000, 0);
    reacted["update_at"] = json!(3100);
    reacted["metadata"] = json!({"reactions": [{
        "user_id": "u2", "post_id": "p2", "emoji_name": "tada", "create_at": 3100
    }]});
    changed.push(reacted);
    // The server lists newest first; the order must not matter.
    changed.reverse();
    on(&server, "GET", "channels/c1/posts?since=1")
        .once(ok(list(&changed)))
        .await;
    request("POST", "posts")
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    failed_send(&path);
    let store = resync(&server, &path).await;

    let mut expected = vec!["p1".to_owned(), "p2".to_owned()];
    // The failed send keeps its place by its time, between gap04 and gap05.
    for i in 0..50 {
        if i == 5 {
            expected.push("me:9".into());
        }
        expected.push(format!("gap{i:02}"));
    }
    assert_eq!(window(&store), expected);

    let p1 = posts::post(store.conn(), "p1").unwrap().unwrap();
    assert_eq!(p1.message, "post p1, edited");
    assert_eq!(p1.edit_at, 3000);
    let p2 = posts::post(store.conn(), "p2").unwrap().unwrap();
    let emoji: Vec<&str> = p2
        .metadata
        .reactions
        .iter()
        .map(|r| r.emoji_name.as_str())
        .collect();
    assert_eq!(emoji, ["tada"]);

    let queued = outbox::get(store.conn(), "me:9").unwrap().unwrap();
    assert_eq!(queued.last_error.as_deref(), Some("Bad post."));
    assert_eq!(queued.attempts, 1);
    server.verify().await;
}

/// A gap too long to backfill starts the channel over, and a failed send
/// survives that too.
#[tokio::test(flavor = "multi_thread")]
async fn a_failed_send_survives_a_channel_reset() {
    let server = server(2000 + 7 * HOUR).await;
    on(&server, "GET", "channels/c1/posts?per_page=60")
        .once(ok(list(&[post_json("p9", 2000 + 7 * HOUR, 0)])))
        .await;
    request("GET", "channels/c1/posts?since=1")
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&server)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    failed_send(&path);
    let store = resync(&server, &path).await;
    assert_eq!(window(&store), ["me:9", "p9"]);
    assert!(posts::post(store.conn(), "p1").unwrap().is_none());
    let queued = outbox::get(store.conn(), "me:9").unwrap().unwrap();
    assert!(queued.last_error.is_some());
    server.verify().await;
}

/// 1000 posts since the cursor is the server's limit: there may be more, so
/// the latest page is loaded instead.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_since_answer_reloads_the_channel() {
    full_since(false).await;
}

/// The same answer is as full with one post in it that does not decode.
#[tokio::test(flavor = "multi_thread")]
async fn a_full_since_answer_with_one_odd_post_still_reloads_the_channel() {
    full_since(true).await;
}

/// When only what is from before the cursor is too much, what came after it is
/// merged, and the rest of the cache stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_burst_before_the_cursor_does_not_reload_the_channel() {
    let server = server(4000).await;
    let burst: Vec<Value> = (0..1000)
        .map(|i| post_json(&format!("s{i}"), 1000 + i, 0))
        .collect();
    on(&server, "GET", "channels/c1/posts?since=1")
        .once(ok(list(&burst)))
        .await;
    on(&server, "GET", "channels/c1/posts?since=2000")
        .once(ok(list(&[post_json("p9", 4000, 0)])))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = resync(&server, &cache(dir.path())).await;
    assert_eq!(window(&store), ["p1", "p2", "p9"]);
    server.verify().await;
}

async fn full_since(odd: bool) {
    let server = server(4000).await;
    let mut full: Vec<Value> = (0..1000)
        .map(|i| post_json(&format!("s{i}"), 3000 + i, 0))
        .collect();
    if odd {
        full[500]["create_at"] = json!("lately");
    }
    for since in [1, 2000] {
        let path = format!("channels/c1/posts?since={since}");
        on(&server, "GET", path).once(ok(list(&full))).await;
    }
    on(&server, "GET", "channels/c1/posts?per_page=60")
        .once(ok(list(&[post_json("p9", 4000, 0)])))
        .await;
    let dir = tempfile::tempdir().unwrap();
    let store = resync(&server, &cache(dir.path())).await;
    assert_eq!(window(&store), ["p9"]);
    server.verify().await;
}

/// A membership or a team that does not decode is left out of the list the
/// server sent, and is not gone for that: what the cache holds for it stays.
#[tokio::test(flavor = "multi_thread")]
async fn one_odd_membership_or_team_is_not_taken_as_left() {
    odd_membership_and_team(
        json!({"channel_id": "c1", "user_id": ME, "msg_count": "three", "msg_count_root": 3}),
        json!({"id": "t1", "name": "one", "display_name": "One", "type": "O",
               "delete_at": "never"}),
    )
    .await;
}

/// Nor one that does not say which it is, as `null` or not at all.
#[tokio::test(flavor = "multi_thread")]
async fn a_membership_or_team_without_its_id_is_not_taken_as_left() {
    odd_membership_and_team(
        json!({"channel_id": null, "user_id": ME, "msg_count": 3, "msg_count_root": 3}),
        json!({"name": "one", "display_name": "One", "type": "O"}),
    )
    .await;
}

async fn odd_membership_and_team(odd_member: Value, odd_team: Value) {
    let server = server(2000).await;
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let store = resync(&server, &path).await;
    let count = |store: &Store, sql: &str| -> i64 {
        store.conn().query_row(sql, [], |row| row.get(0)).unwrap()
    };
    let member = "SELECT count(*) FROM channel_members WHERE channel_id = 'c1'";
    let team = "SELECT count(*) FROM teams WHERE id = 't1'";
    assert_eq!((count(&store, member), count(&store, team)), (1, 1));
    drop(store);

    let server = common::server().await;
    let members = format!("users/{ME}/teams/t1/channels/members");
    on(&server, "GET", "users/me/teams/t1/channels")
        .instead(json!([
            {"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1",
             "last_post_at": 2000, "total_msg_count": 3, "total_msg_count_root": 3},
            {"id": "c2", "team_id": "t1", "type": "O", "name": "c2", "display_name": "C2"}]))
        .await;
    on(&server, "GET", members)
        .instead(json!([
            odd_member,
            {"channel_id": "c2", "user_id": ME}]))
        .await;
    let store = resync(&server, &path).await;
    let members_left = count(&store, member);
    drop(store);

    // And where team t1 has text for a time, beside another team.
    on(&server, "GET", "users/me/teams")
        .instead(json!([
            odd_team,
            {"id": "t2", "name": "two", "display_name": "Two", "type": "O"}]))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    let _ = tokio::time::timeout(Duration::from_secs(5), async {
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    drop(sync);
    tokio::time::sleep(Duration::from_millis(200)).await;
    let store = Store::open(&path).unwrap();
    let teams_left = count(&store, team);
    let channels_left = count(&store, "SELECT count(*) FROM channels WHERE team_id = 't1'");
    assert_eq!(count(&store, "SELECT count(*) FROM teams WHERE id = ''"), 0);
    assert_eq!(
        (members_left, teams_left, channels_left > 0),
        (1, 1, true),
        "(c1 membership, team t1, t1's channels) still cached"
    );
}

/// A category or a preference that does not decode is not one the user
/// removed: the cached ones stay, and the readable ones are still stored.
#[tokio::test(flavor = "multi_thread")]
async fn one_odd_category_or_preference_does_not_remove_the_cached_ones() {
    odd_category_and_preference(
        ("display_name", json!(["not", "a", "name"])),
        ("value", json!({"not": "text"})),
    )
    .await;
}

/// Nor does one that does not say which it is.
#[tokio::test(flavor = "multi_thread")]
async fn a_category_or_preference_without_its_name_does_not_remove_the_cached_ones() {
    odd_category_and_preference(("id", Value::Null), ("name", Value::Null)).await;
}

/// Nor a preference that says nothing of its value.
#[tokio::test(flavor = "multi_thread")]
async fn a_preference_without_its_value_does_not_empty_the_cached_one() {
    let store = odd_category_and_preference(("id", Value::Null), ("value", Value::Null)).await;
    assert_eq!(store, "1");
}

async fn odd_category_and_preference(
    in_category: (&str, Value),
    in_preference: (&str, Value),
) -> String {
    let server = server(2000).await;
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let kept = |name: &str| json!({"user_id": ME, "category": "kept", "name": name, "value": "1"});
    on(&server, "GET", "users/me/preferences")
        .instead(json!([kept("a"), kept("b")]))
        .await;
    let categories = "users/me/teams/t1/channels/categories";
    let category = |id: &str| {
        json!({"id": id, "team_id": "t1", "type": "custom", "display_name": id,
        "channel_ids": ["c1"]})
    };
    on(&server, "GET", categories)
        .instead(json!({"categories": [category("one"), category("two")], "order": ["one", "two"]}))
        .await;
    let store = resync(&server, &path).await;
    let count = |store: &Store, sql: &str| -> i64 {
        store.conn().query_row(sql, [], |row| row.get(0)).unwrap()
    };
    let preferences = "SELECT count(*) FROM preferences WHERE category = 'kept'";
    assert_eq!(count(&store, preferences), 2);
    assert_eq!(
        sidebar::category_order(store.conn(), "t1").unwrap(),
        ["one", "two"]
    );
    drop(store);

    // Answers given `instead` do not replace each other: another server.
    let server = self::server(2000).await;
    let mut odd = kept("b");
    odd[in_preference.0] = in_preference.1;
    on(&server, "GET", "users/me/preferences")
        .instead(json!([kept("a"), odd, kept("c")]))
        .await;
    let mut odd = category("two");
    odd[in_category.0] = in_category.1;
    on(&server, "GET", categories)
        .instead(json!({"categories": [category("one"), odd], "order": ["one", "two"]}))
        .await;
    let store = resync(&server, &path).await;
    assert_eq!(
        count(&store, preferences),
        3,
        "a, the cached b, and the new c"
    );
    let cached = sidebar::preference(store.conn(), "kept", "b").unwrap();
    assert_eq!(
        sidebar::category_order(store.conn(), "t1").unwrap(),
        ["one", "two"]
    );
    drop(store);

    // Whole again, and without them: now they are gone.
    let server = self::server(2000).await;
    on(&server, "GET", "users/me/preferences")
        .instead(json!([kept("a")]))
        .await;
    on(&server, "GET", categories)
        .instead(json!({"categories": [category("one")], "order": ["one"]}))
        .await;
    let store = resync(&server, &path).await;
    assert_eq!(count(&store, preferences), 1);
    assert_eq!(
        sidebar::category_order(store.conn(), "t1").unwrap(),
        ["one"]
    );
    cached.unwrap()
}
