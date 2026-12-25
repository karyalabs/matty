//! Search shows this computer's matches first and the server's in their
//! place, and keeps this computer's when the server does not answer (#2118).

use std::time::Duration;

use crate::common::{connected, get, next, ok, on, refused, server, server_unpooled};
use matty_sync::{Answered, ChangeSet, Command, CommandError, SyncHandle};
use serde_json::{Value, json};
use wiremock::MockServer;
use wiremock::matchers::body_partial_json;

type Changes = async_channel::Receiver<ChangeSet>;

fn post(id: &str, create_at: i64, message: &str) -> Value {
    json!({"id": id, "channel_id": "c1", "user_id": "ada", "create_at": create_at,
           "update_at": create_at, "message": message})
}

fn list(posts: &[Value]) -> Value {
    let order: Vec<_> = posts.iter().map(|post| post["id"].clone()).collect();
    let posts: serde_json::Map<_, _> = posts
        .iter()
        .map(|post| (post["id"].as_str().unwrap().to_owned(), post.clone()))
        .collect();
    json!({"order": order, "posts": posts})
}

/// Puts two posts about lunch, one about tea and a join on `server`'s
/// channel.
async fn with_posts(server: &MockServer) {
    let mut joined = post("p4", DAY + 400, "ada joined, in time for lunch");
    joined["type"] = json!("system_join_channel");
    get(
        "users/me/channels/c1/posts/unread",
        list(&[
            joined,
            post("p3", DAY + 300, "tea"),
            post("p2", DAY + 200, "Lunches are on"),
            post("p1", 100, "lunch?"),
        ]),
    )
    .with_priority(1)
    .mount(server)
    .await;
}

/// The start of 2 January 1970, UTC.
const DAY: i64 = 86_400_000;

/// A connected engine that has read the channel.
async fn reading(server: &MockServer) -> (SyncHandle, Changes) {
    let (sync, changes) = connected(server).await;
    // It is in the cache once a view of it says so.
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    next(
        &changes,
        |c| matches!(c, ChangeSet::Posts { posts, .. } if posts.len() == 4),
    )
    .await;
    (sync, changes)
}

fn search(id: u64, terms: &str, page: u32, all_teams: bool) -> Command {
    Command::Search {
        id,
        team_id: "t1".into(),
        terms: terms.into(),
        time_zone_offset: 0,
        page,
        all_teams,
        cached_first: true,
    }
}

/// What came of a search: its number, who answered, the page and posts, or
/// the error.
#[derive(Debug, PartialEq)]
enum Came {
    Found(u64, Answered, u32, Vec<String>),
    Failed(u64, CommandError),
}

fn found(id: u64, by: Answered, page: u32, posts: &[&str]) -> Came {
    Came::Found(
        id,
        by,
        page,
        posts.iter().map(|id| id.to_string()).collect(),
    )
}

/// The next `count` answers to searches.
async fn answers(changes: &Changes, count: usize) -> Vec<Came> {
    let mut came = Vec::new();
    while came.len() < count {
        let change = next(changes, |c| {
            matches!(c, ChangeSet::Search { .. } | ChangeSet::SearchFailed { .. })
        })
        .await;
        came.push(match change {
            ChangeSet::Search {
                id,
                by,
                page,
                posts,
                more,
                ..
            } => {
                assert!(!more, "no page here is full");
                let posts = posts.iter().map(|post| post.id.clone()).collect();
                Came::Found(id, by, page, posts)
            }
            ChangeSet::SearchFailed { id, error } => Came::Failed(id, error),
            _ => unreachable!(),
        });
    }
    came
}

/// The server answers a search for `terms`, slowly.
async fn slow(server: &MockServer, path: &str, terms: &str, posts: &[Value], ms: u64) {
    on(server, "POST", path)
        .and(body_partial_json(json!({"terms": terms})))
        .answer(ok(list(posts)).set_delay(Duration::from_millis(ms)))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cached_matches_come_first_and_the_servers_answer_after() {
    let server = server().await;
    with_posts(&server).await;
    slow(
        &server,
        "teams/t1/posts/search",
        "lunch",
        &[post("p9", 900, "lunch again"), post("p1", 100, "lunch?")],
        300,
    )
    .await;
    let (sync, changes) = reading(&server).await;
    sync.send(search(7, "lunch", 0, false));
    assert_eq!(
        answers(&changes, 2).await,
        [
            // Not the join: the server does not search those either.
            found(7, Answered::CacheFirst, 0, &["p2", "p1"]),
            found(7, Answered::Server, 0, &["p9", "p1"]),
        ]
    );

    // The phone app only wants the server's.
    let mut asked = search(8, "lunch", 0, false);
    if let Command::Search { cached_first, .. } = &mut asked {
        *cached_first = false;
    }
    sync.send(asked);
    assert_eq!(
        answers(&changes, 1).await,
        [found(8, Answered::Server, 0, &["p9", "p1"])]
    );
}

/// "Nothing matched" is for the server to say, and a further page only
/// comes from who gave the first.
#[tokio::test(flavor = "multi_thread")]
async fn nothing_cached_and_later_pages_wait_for_the_server() {
    let server = server().await;
    with_posts(&server).await;
    slow(&server, "teams/t1/posts/search", "dinner", &[], 100).await;
    slow(&server, "teams/t1/posts/search", "lunch", &[], 100).await;
    let (sync, changes) = reading(&server).await;
    sync.send(search(1, "dinner", 0, false));
    assert_eq!(
        answers(&changes, 1).await,
        [found(1, Answered::Server, 0, &[])]
    );
    sync.send(search(2, "lunch", 1, false));
    assert_eq!(
        answers(&changes, 1).await,
        [found(2, Answered::Server, 1, &[])]
    );
}

/// Each answer names its search, so the late one to the same words in this
/// team is not taken for the one that covers every team.
#[tokio::test(flavor = "multi_thread")]
async fn the_same_words_searched_twice_are_told_apart() {
    let server = server().await;
    with_posts(&server).await;
    slow(
        &server,
        "teams/t1/posts/search",
        "tea",
        &[post("p3", DAY + 300, "tea")],
        600,
    )
    .await;
    let everywhere = [post("p8", 800, "tea too"), post("p3", DAY + 300, "tea")];
    slow(&server, "posts/search", "tea", &everywhere, 100).await;
    let (sync, changes) = reading(&server).await;
    sync.send(search(1, "tea", 0, false));
    sync.send(search(2, "tea", 0, true));
    assert_eq!(
        answers(&changes, 4).await,
        [
            found(1, Answered::CacheFirst, 0, &["p3"]),
            found(2, Answered::CacheFirst, 0, &["p3"]),
            found(2, Answered::Server, 0, &["p8", "p3"]),
            found(1, Answered::Server, 0, &["p3"]),
        ]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_the_server_refuses_says_which_it_was() {
    let server = server().await;
    with_posts(&server).await;
    on(&server, "POST", "teams/t1/posts/search")
        .answer(refused(501, "store.disabled", "Searching is off."))
        .await;
    let (sync, changes) = reading(&server).await;
    sync.send(search(3, "lunch", 0, false));
    let came = answers(&changes, 2).await;
    assert_eq!(came[0], found(3, Answered::CacheFirst, 0, &["p2", "p1"]));
    assert!(
        matches!(
            &came[1],
            Came::Failed(
                3,
                CommandError::Server {
                    action: "search",
                    ..
                }
            )
        ),
        "{came:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_search_with_the_connection_gone_keeps_what_is_cached() {
    let server = server_unpooled().await;
    with_posts(&server).await;
    let (sync, changes) = reading(&server).await;
    drop(server);
    sync.send(search(4, "lunch", 0, false));
    sync.send(search(5, "dinner", 0, false));
    let mut came = answers(&changes, 3).await;
    assert_eq!(
        came.remove(0),
        found(4, Answered::CacheFirst, 0, &["p2", "p1"])
    );
    let action = "search";
    let offline = |id| Came::Failed(id, CommandError::Offline { action });
    assert!(
        came.contains(&offline(4)) && came.contains(&offline(5)),
        "{came:?}"
    );
}

/// The filters the server knows narrow the cached matches too, or they
/// would show and then go.
#[tokio::test(flavor = "multi_thread")]
async fn cached_matches_keep_to_the_filters() {
    let server = server().await;
    with_posts(&server).await;
    on(&server, "POST", "users/ids")
        .answer(json!([{"id": "ada", "username": "ada"}]))
        .await;
    for path in ["teams/t1/posts/search", "posts/search"] {
        on(&server, "POST", path)
            .answer(refused(501, "store.disabled", "Searching is off."))
            .await;
    }
    let (sync, changes) = reading(&server).await;
    next(
        &changes,
        |c| matches!(c, ChangeSet::Users(users) if users.iter().any(|user| user.id == "ada")),
    )
    .await;
    for (id, (terms, want)) in [
        ("lunch on:1970-01-01", &["p1"][..]),
        ("lunch on:1970-1-2", &["p2"]),
        ("lunch before:1970-01-02", &["p1"]),
        ("lunch after:1970-01-01", &["p2"]),
        ("lunch after:1970-01-02", &[]),
        ("lunch -on:1970-01-01", &["p2"]),
        ("lunch on:soon", &[]),
        ("from:ada from:nobody", &["p3", "p2", "p1"]),
        ("lunch from:nobody", &[]),
        ("lunch -from:ada", &[]),
        ("tea in:c1", &["p3"]),
        ("tea in:elsewhere", &[]),
        ("tea -in:c1", &[]),
    ]
    .into_iter()
    .enumerate()
    {
        let id = id as u64;
        for all_teams in [false, true] {
            sync.send(search(id, terms, 0, all_teams));
            let mut came = answers(&changes, 1).await;
            if !want.is_empty() {
                assert_eq!(came, [found(id, Answered::CacheFirst, 0, want)], "{terms}");
                came = answers(&changes, 1).await;
            }
            assert!(matches!(came[..], [Came::Failed(..)]), "{terms}: {came:?}");
        }
    }
}
