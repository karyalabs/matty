//! Older posts load page by page, until the channel's first post.

use crate::common::{self, ME, next, ok, on, opened, opened_over, request, server, wait_for};
use matty_store::Store;
use matty_sync::{ChangeSet, Command};
use serde_json::{Value, json};
use wiremock::ResponseTemplate;
use wiremock::matchers::query_param;

fn post(id: &str, at: i64) -> Value {
    json!({"id": id, "channel_id": "c1", "user_id": ME, "create_at": at,
           "update_at": at, "message": id})
}

fn ids(change: &ChangeSet) -> Vec<String> {
    let ChangeSet::Posts { posts, .. } = change else {
        unreachable!()
    };
    posts.iter().map(|post| post.id.clone()).collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn older_posts_reach_back_to_the_first() {
    let server = server().await;
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/c1/posts/unread"),
    )
    .instead(json!({
        "order": ["p3", "p2"],
        "posts": {"p2": post("p2", 20), "p3": post("p3", 30)},
        "prev_post_id": "p1"
    }))
    .await;
    request("GET", "channels/c1/posts?before=p2")
        .respond_with(ok(json!({
            "order": ["p1"],
            "posts": {"p1": post("p1", 10)},
            "prev_post_id": ""
        })))
        .up_to_n_times(1)
        .mount(&server)
        .await;

    let (sync, changes) = opened(&server);
    let shown = next(
        &changes,
        |c| matches!(c, ChangeSet::Posts { posts, .. } if posts.len() == 2),
    )
    .await;
    assert_eq!(ids(&shown), ["p2", "p3"]);

    sync.send(Command::LoadOlder {
        channel_id: "c1".into(),
    });
    let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
    assert!(matches!(
        history,
        ChangeSet::History {
            at_start: true,
            failed: false,
            ..
        }
    ));
    let shown = next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await;
    assert_eq!(ids(&shown), ["p1", "p2", "p3"]);

    // Nothing is left to load, so asking again only says so.
    sync.send(Command::LoadOlder {
        channel_id: "c1".into(),
    });
    let again = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
    assert!(matches!(again, ChangeSet::History { at_start: true, .. }));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_failed_page_says_so_and_can_be_asked_again() {
    let server = server().await;
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/c1/posts/unread"),
    )
    .instead(json!({
        "order": ["p2"], "posts": {"p2": post("p2", 20)}, "prev_post_id": "p1"
    }))
    .await;
    on(&server, "GET", "channels/c1/posts")
        .answer(ResponseTemplate::new(500))
        .await;

    let (sync, changes) = opened(&server);
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.len() == 1);
    for _ in 0..2 {
        sync.send(Command::LoadOlder {
            channel_id: "c1".into(),
        });
        let failed = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
        assert!(matches!(
            failed,
            ChangeSet::History {
                at_start: false,
                failed: true,
                ..
            }
        ));
    }
}

/// A channel whose newest posts are p8 and p9, with p1 to p7 on the server.
async fn long_channel() -> wiremock::MockServer {
    with_long_channel(server().await).await
}

async fn with_long_channel(server: wiremock::MockServer) -> wiremock::MockServer {
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/c1/posts/unread"),
    )
    .instead(json!({
        "order": ["p9", "p8"],
        "posts": {"p8": post("p8", 80), "p9": post("p9", 90)},
        "prev_post_id": "p7"
    }))
    .await;
    common::get("posts/p3", post("p3", 30)).mount(&server).await;
    let page = |key: &str, at: &str, body: Value| {
        request("GET", "channels/c1/posts")
            .and(query_param(key, at))
            .respond_with(ok(body))
    };
    for mock in [
        page(
            "before",
            "p3",
            json!({"order": ["p2", "p1"], "posts": {"p1": post("p1", 10), "p2": post("p2", 20)},
                   "prev_post_id": ""}),
        ),
        page(
            "after",
            "p3",
            json!({"order": ["p4"], "posts": {"p4": post("p4", 40)}, "next_post_id": "p5"}),
        ),
        page(
            "after",
            "p4",
            json!({"order": ["p7", "p6", "p5"],
                   "posts": {"p5": post("p5", 50), "p6": post("p6", 60), "p7": post("p7", 70)},
                   "next_post_id": ""}),
        ),
    ] {
        mock.mount(&server).await;
    }
    server
}

#[tokio::test(flavor = "multi_thread")]
async fn a_jump_shows_the_posts_around_an_old_post_then_pages_forward() {
    let server = long_channel().await;
    let (sync, changes) = opened(&server);
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.len() == 2);

    sync.send(Command::LoadAround {
        channel_id: "c1".into(),
        post_id: "p3".into(),
    });
    let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
    assert!(matches!(
        history,
        ChangeSet::History {
            at_start: true,
            at_end: false,
            failed: false,
            ..
        }
    ));
    let shown = next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await;
    assert_eq!(ids(&shown), ["p1", "p2", "p3", "p4"]);

    // Newer pages until the newest post, which joins the latest posts.
    sync.send(Command::LoadNewer {
        channel_id: "c1".into(),
    });
    let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
    assert!(matches!(history, ChangeSet::History { at_end: true, .. }));
    let shown = next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await;
    assert_eq!(
        ids(&shown),
        ["p1", "p2", "p3", "p4", "p5", "p6", "p7", "p8", "p9"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_jump_to_a_reply_names_its_thread() {
    let threads = json!({"CollapsedThreads": "always_on"});
    let server = with_long_channel(common::server_with_config(threads).await).await;
    let mut reply = post("r1", 35);
    reply["root_id"] = json!("p3");
    common::get("posts/r1", reply).mount(&server).await;
    let (sync, changes) = opened(&server);
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.len() == 2);

    sync.send(Command::LoadAround {
        channel_id: "c1".into(),
        post_id: "r1".into(),
    });
    let named = next(&changes, |c| matches!(c, ChangeSet::InThread { .. })).await;
    assert!(matches!(
        named,
        ChangeSet::InThread { post_id, root_id, .. } if post_id == "r1" && root_id == "p3"
    ));
}

#[tokio::test(flavor = "multi_thread")]
async fn jumping_back_to_the_latest_leaves_the_history_window() {
    let server = long_channel().await;
    let (sync, changes) = opened(&server);
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.len() == 2);
    sync.send(Command::LoadAround {
        channel_id: "c1".into(),
        post_id: "p3".into(),
    });
    let shown = next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await;
    assert_eq!(ids(&shown), ["p1", "p2", "p3", "p4"]);

    sync.send(Command::LoadLatest {
        channel_id: "c1".into(),
    });
    let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
    assert!(matches!(history, ChangeSet::History { at_end: true, .. }));
    // The jump's posts stay out: p5 to p7 were never loaded, so they
    // would show above a gap.
    let shown = next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await;
    assert_eq!(ids(&shown), ["p8", "p9"]);

    // Older pages come from the server and take the jump's posts back in
    // once they reach them.
    for (before, body) in [
        (
            "p8",
            json!({"order": ["p7", "p6", "p5"],
                   "posts": {"p5": post("p5", 50), "p6": post("p6", 60), "p7": post("p7", 70)},
                   "prev_post_id": "p4"}),
        ),
        (
            "p5",
            json!({"order": ["p4", "p3"], "posts": {"p3": post("p3", 30), "p4": post("p4", 40)},
                   "prev_post_id": "p2"}),
        ),
    ] {
        on(&server, "GET", "channels/c1/posts")
            .and(query_param("before", before))
            .answer(ok(body))
            .await;
    }
    sync.send(Command::LoadOlder {
        channel_id: "c1".into(),
    });
    let shown = next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await;
    assert_eq!(ids(&shown), ["p5", "p6", "p7", "p8", "p9"]);
    sync.send(Command::LoadOlder {
        channel_id: "c1".into(),
    });
    let shown = next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await;
    assert_eq!(ids(&shown), ["p3", "p4", "p5", "p6", "p7", "p8", "p9"]);
}

/// A reply the store holds needs no answer first to know its thread, so
/// nothing is asked for around the reply itself.
#[tokio::test(flavor = "multi_thread")]
async fn a_jump_to_a_known_reply_asks_only_around_its_thread() {
    let threads = json!({"CollapsedThreads": "always_on"});
    let server = with_long_channel(common::server_with_config(threads).await).await;
    let mut reply = post("r1", 35);
    reply["root_id"] = json!("p3");
    common::get("posts/r1", reply.clone()).mount(&server).await;
    let thread = json!({"order": ["r1", "p3"], "posts": {"p3": post("p3", 30), "r1": reply}});
    common::get("posts/p3/thread", thread).mount(&server).await;
    let (sync, changes) = opened(&server);
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.len() == 2);
    sync.send(Command::OpenThread {
        root_id: "p3".into(),
    });
    wait_for!(changes, ChangeSet::Thread { posts, .. } if posts.len() == 2);

    sync.send(Command::LoadAround {
        channel_id: "c1".into(),
        post_id: "r1".into(),
    });
    next(&changes, |c| matches!(c, ChangeSet::InThread { .. })).await;
    let requests = server.received_requests().await.unwrap();
    let around_the_reply = (requests.iter())
        .filter(|r| r.url.query().is_some_and(|q| q.contains("=r1")))
        .count();
    assert_eq!(around_the_reply, 0);
}

/// A channel of `count` posts, `q0000` the oldest, served page by page as
/// the server would: `before` and `after` another post, newest first.
struct Pages(usize);

impl Pages {
    fn id(i: usize) -> String {
        format!("q{i:04}")
    }

    fn list(&self, range: std::ops::Range<usize>) -> Value {
        let posts: serde_json::Map<String, Value> = range
            .clone()
            .map(|i| (Self::id(i), post(&Self::id(i), 1_000 + i as i64 * 10)))
            .collect();
        let order: Vec<String> = range.clone().rev().map(Self::id).collect();
        json!({
            "order": order,
            "posts": posts,
            "prev_post_id": if range.start == 0 { String::new() } else { Self::id(range.start - 1) },
            "next_post_id": if range.end >= self.0 { String::new() } else { Self::id(range.end) },
        })
    }
}

impl wiremock::Respond for Pages {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let param = |key: &str| {
            request
                .url
                .query_pairs()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v[1..].parse::<usize>().unwrap())
        };
        let mut query = request.url.query_pairs();
        let size = query.find(|(k, _)| k == "per_page").map(|(_, v)| v);
        let size: usize = size.map_or(60, |size| size.parse().unwrap());
        let range = match (param("before"), param("after")) {
            (Some(at), _) => at.saturating_sub(size)..at,
            (_, Some(at)) => at + 1..(at + 1 + size).min(self.0),
            _ => self.0 - size..self.0,
        };
        ok(self.list(range))
    }
}

fn pages_asked(requests: &[wiremock::Request], key: &str) -> usize {
    requests
        .iter()
        .filter(|r| r.url.path() == "/api/v4/channels/c1/posts")
        .filter(|r| r.url.query_pairs().any(|(k, _)| k == key))
        .count()
}

/// Reading far back keeps at most ten pages loaded (#786): the newest posts
/// leave the snapshot, and paging back down reads them from the store
/// instead of the server.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_read_back_keeps_a_bounded_window() {
    let server = server().await;
    let all = 1_200;
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/c1/posts/unread"),
    )
    .instead(ok(Pages(all).list(all - 60..all)))
    .await;
    request("GET", "channels/c1/posts")
        .respond_with(Pages(all))
        .mount(&server)
        .await;
    let (sync, changes) = opened(&server);
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.len() == 60);

    // Fifteen pages up: 960 posts read, never more than 600 held.
    let mut shown = Vec::new();
    for page in 1..=15 {
        sync.send(Command::LoadOlder {
            channel_id: "c1".into(),
        });
        // The posts may also come again for another reason than this page.
        while shown.first() != Some(&Pages::id(all - 60 * (page + 1))) {
            shown = ids(&next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await);
            assert!(shown.len() <= 600, "{} posts loaded", shown.len());
        }
    }
    assert_eq!(shown.len(), 600);
    assert_eq!(shown.first().unwrap(), &Pages::id(all - 960));
    assert_eq!(shown.last().unwrap(), &Pages::id(all - 361));
    let asked_older = pages_asked(&server.received_requests().await.unwrap(), "before");
    assert_eq!(asked_older, 15);

    // Back down to the newest post, all from the store.
    let mut at_end = false;
    for page in 1..=10 {
        sync.send(Command::LoadNewer {
            channel_id: "c1".into(),
        });
        let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
        if matches!(history, ChangeSet::History { at_end: true, .. }) {
            at_end = true;
            break;
        }
        while shown.last() != Some(&Pages::id(all - 361 + 60 * page)) {
            shown = ids(&next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await);
            assert!(shown.len() <= 600, "{} posts loaded", shown.len());
        }
    }
    assert!(at_end);
    while shown.last() != Some(&Pages::id(all - 1)) {
        shown = ids(&next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await);
    }
    assert_eq!(shown.len(), 600);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(pages_asked(&requests, "after"), 0);

    // And up again: the top that was dropped on the way down comes back
    // from the store too.
    sync.send(Command::LoadOlder {
        channel_id: "c1".into(),
    });
    while shown.first() != Some(&Pages::id(all - 660)) {
        shown = ids(&next(&changes, |c| matches!(c, ChangeSet::Posts { .. })).await);
    }
    assert!(shown.len() <= 600);
    let requests = server.received_requests().await.unwrap();
    assert_eq!(pages_asked(&requests, "before"), asked_older);
}

/// A thread's root stored from Threads, then its channel opened: the root
/// does not reach the opened page, so it waits for older pages rather than
/// show above a gap (#1015).
#[tokio::test(flavor = "multi_thread")]
async fn a_stored_post_that_does_not_reach_the_opened_page_stays_out() {
    let server = long_channel().await;
    let mut store = Store::open_in_memory().unwrap();
    let root: matty_api::models::Post = serde_json::from_value(post("p3", 30)).unwrap();
    let tx = store.write().unwrap();
    matty_store::posts::insert_posts(&tx, &[root]).unwrap();
    tx.commit().unwrap();
    let (_sync, changes) = opened_over(store, &server);
    let shown = next(
        &changes,
        |c| matches!(c, ChangeSet::Posts { posts, .. } if posts.iter().any(|p| p.id == "p9")),
    )
    .await;
    assert_eq!(ids(&shown), ["p8", "p9"]);
}

/// Without collapsed threads a page brings the roots of its replies, however
/// old: they are not the page's posts, so one waits until older pages reach
/// it, here and in the page before.
#[tokio::test(flavor = "multi_thread")]
async fn an_old_root_that_came_with_a_page_waits_for_its_place() {
    let reply = |id: &str, at: i64| {
        let mut reply = post(id, at);
        reply["root_id"] = "p1".into();
        reply
    };
    let server = server().await;
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/c1/posts/unread"),
    )
    .instead(json!({
        "order": ["p9", "p8"],
        "posts": {"p1": post("p1", 10), "p8": post("p8", 80), "p9": reply("p9", 90)},
        "prev_post_id": "p7"
    }))
    .await;
    for (before, page) in [
        (
            "p8",
            json!({
                "order": ["p7", "p6"],
                "posts": {"p1": post("p1", 10), "p6": post("p6", 60), "p7": reply("p7", 70)},
                "prev_post_id": "p5"
            }),
        ),
        (
            "p6",
            json!({"order": ["p1"], "posts": {"p1": post("p1", 10)}, "prev_post_id": ""}),
        ),
    ] {
        request("GET", "channels/c1/posts")
            .and(query_param("before", before))
            .respond_with(ok(page))
            .mount(&server)
            .await;
    }
    let (sync, changes) = opened(&server);
    let holds = |id: &'static str| move |c: &ChangeSet| matches!(c, ChangeSet::Posts { posts, .. } if posts.iter().any(|p| p.id == id));
    assert_eq!(ids(&next(&changes, holds("p9")).await), ["p8", "p9"]);
    let older = || {
        sync.send(Command::LoadOlder {
            channel_id: "c1".into(),
        });
    };
    older();
    let shown = next(&changes, holds("p7")).await;
    assert_eq!(ids(&shown), ["p6", "p7", "p8", "p9"]);
    older();
    let shown = next(&changes, holds("p1")).await;
    assert_eq!(ids(&shown), ["p1", "p6", "p7", "p8", "p9"]);
}

/// A message that was never sent shows at its old time, but older pages
/// start at the oldest one the server knows.
#[tokio::test(flavor = "multi_thread")]
async fn older_posts_are_asked_for_from_one_the_server_knows() {
    use matty_store::outbox::{self, Outgoing};
    let server = long_channel().await;
    request("GET", "channels/c1/posts?before=p8")
        .respond_with(ok(json!({
            "order": ["p7"], "posts": {"p7": post("p7", 70)}, "prev_post_id": "p6"
        })))
        .mount(&server)
        .await;
    let store = Store::open_in_memory().unwrap();
    let mut unsent = post("me:1", 50);
    unsent["pending_post_id"] = json!("me:1");
    let unsent: matty_api::models::Post = serde_json::from_value(unsent).unwrap();
    matty_store::posts::insert_posts(store.conn(), &[unsent]).unwrap();
    let queued = Outgoing {
        pending_post_id: "me:1".into(),
        channel_id: "c1".into(),
        attempts: 1,
        last_error: Some("Bad post.".into()),
        ..Outgoing::default()
    };
    outbox::push(store.conn(), &queued).unwrap();
    let (sync, changes) = opened_over(store, &server);
    let shown = next(
        &changes,
        |c| matches!(c, ChangeSet::Posts { posts, .. } if posts.iter().any(|p| p.id == "p9")),
    )
    .await;
    assert_eq!(ids(&shown), ["me:1", "p8", "p9"]);

    sync.send(Command::LoadOlder {
        channel_id: "c1".into(),
    });
    let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
    assert!(matches!(history, ChangeSet::History { failed: false, .. }));
}

/// More unread messages than the page around the first of them holds: the rest
/// comes too, rather than the channel ending early and counting as read.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_opens_up_to_its_newest_post() {
    for (count, first, shown) in [(150, 0, 150), (300, 0, 300), (900, 780, 120)] {
        let server = long_unread(count).await;
        let (_sync, changes) = opened(&server);
        let ids = next_shown(&changes).await;
        assert_eq!(ids.len(), shown);
        assert_eq!(ids.first(), Some(&Pages::id(first)));
        assert_eq!(ids.last(), Some(&Pages::id(count - 1)));
    }
}

/// A channel of `count` posts whose first hundred came with its unread page.
async fn long_unread(count: usize) -> wiremock::MockServer {
    let server = server().await;
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/c1/posts/unread"),
    )
    .instead(Pages(count).list(0..100))
    .await;
    request("GET", "channels/c1/posts")
        .respond_with(Pages(count))
        .mount(&server)
        .await;
    server
}

async fn next_shown(changes: &async_channel::Receiver<ChangeSet>) -> Vec<String> {
    let some = |c: &ChangeSet| matches!(c, ChangeSet::Posts { posts, .. } if !posts.is_empty());
    ids(&next(changes, some).await)
}

/// The rest of a long unread page doesn't come: the newest posts do.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_whose_rest_fails_opens_on_its_newest_page() {
    let server = long_unread(300).await;
    request("GET", "channels/c1/posts?after=q0099")
        .respond_with(ResponseTemplate::new(500))
        .with_priority(1)
        .mount(&server)
        .await;
    let (_sync, changes) = opened(&server);
    let shown = next_shown(&changes).await;
    assert_eq!(shown.first(), Some(&Pages::id(180)));
    assert_eq!(shown.last(), Some(&Pages::id(299)));
}

/// Fetched before it opens, a long page still shows from its first unread.
#[tokio::test(flavor = "multi_thread")]
async fn a_long_page_fetched_ahead_shows_whole() {
    let server = long_unread(300).await;
    let (sync, changes) = common::spawned(&server);
    sync.send(Command::Peek {
        channel_id: "c1".into(),
    });
    wait_for!(changes, ChangeSet::Peeked { posts, .. } if !posts.is_empty());
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    assert_eq!(next_shown(&changes).await.len(), 300);
}

/// An older page asked for from the cached posts, landing after the newest
/// page left those behind, doesn't bring them back above a gap.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_page_from_before_a_gap_stays_out() {
    let server = long_unread(900).await;
    let slow = |list: Value, ms| ok(list).set_delay(std::time::Duration::from_millis(ms));
    request("GET", format!("users/{ME}/channels/c1/posts/unread"))
        .respond_with(slow(Pages(900).list(40..160), 300))
        .with_priority(1)
        .mount(&server)
        .await;
    request("GET", "channels/c1/posts?before=q0040")
        .respond_with(slow(Pages(900).list(0..40), 1_000))
        .with_priority(1)
        .mount(&server)
        .await;
    let store = Store::open_in_memory().unwrap();
    let cached: Vec<matty_api::models::Post> = (40..100)
        .map(|i| serde_json::from_value(post(&Pages::id(i), 1_000 + i as i64 * 10)).unwrap())
        .collect();
    matty_store::posts::insert_posts(store.conn(), &cached).unwrap();
    let (sync, changes) = opened_over(store, &server);
    next(&changes, |c| {
        matches!(c, ChangeSet::Connection(matty_sync::Connection::Loaded))
    })
    .await;
    let older = || {
        sync.send(Command::LoadOlder {
            channel_id: "c1".into(),
        })
    };
    older();
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.iter().any(|p| p.id == "q0899"));
    let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
    assert!(
        matches!(
            history,
            ChangeSet::History {
                at_start: false,
                failed: false,
                ..
            }
        ),
        "{history:?}"
    );
    older();
    let shown = next_shown(&changes).await;
    assert_eq!(shown.first(), Some(&Pages::id(720)));
    assert_eq!(shown.len(), 180);
}

/// The first message of a new direct message tops the channel while it is
/// still on its way, with no post the server knows below it. That is its
/// start, not a failed page (#2373) nor one that never ends.
#[tokio::test(flavor = "multi_thread")]
async fn an_empty_channels_first_message_starts_it() {
    let server = server().await;
    on(
        &server,
        "GET",
        format!("users/{ME}/channels/c1/posts/unread"),
    )
    .instead(json!({"order": [], "posts": {}, "prev_post_id": ""}))
    .await;
    // As the server answers for a post it doesn't know.
    request("GET", "channels/c1/posts?before=me:1")
        .respond_with(ResponseTemplate::new(400))
        .with_priority(1)
        .mount(&server)
        .await;
    on(&server, "GET", "channels/c1/posts")
        .instead(json!({"order": [], "posts": {}, "prev_post_id": ""}))
        .await;
    let mut made = post("p1", 10);
    made["pending_post_id"] = json!("me:1");
    request("POST", "posts")
        .respond_with(ok(made).set_delay(std::time::Duration::from_millis(500)))
        .with_priority(1)
        .mount(&server)
        .await;

    let (sync, changes) = common::connected(&server).await;
    let older = || {
        sync.send(Command::LoadOlder {
            channel_id: "c1".into(),
        })
    };
    let top = async || {
        let history = next(&changes, |c| matches!(c, ChangeSet::History { .. })).await;
        assert!(
            matches!(
                history,
                ChangeSet::History {
                    at_start: true,
                    failed: false,
                    ..
                }
            ),
            "{history:?}"
        );
    };
    sync.send(Command::SendPost {
        pending_post_id: "me:1".into(),
        channel_id: "c1".into(),
        root_id: String::new(),
        message: "hello".into(),
        file_ids: Vec::new(),
        local_files: Vec::new(),
        props: Default::default(),
        kind: String::new(),
        priority: None,
    });
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.iter().any(|p| p.id == "me:1"));
    older();
    top().await;
    wait_for!(changes, ChangeSet::Posts { posts, .. } if posts.iter().any(|p| p.id == "p1"));
    older();
    top().await;
}
