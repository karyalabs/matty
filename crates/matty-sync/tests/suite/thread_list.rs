//! The Threads view (#124): opening it reads the followed threads from the
//! server, and reading or unfollowing one shows at once and reaches the
//! server.

use crate::common::{
    self, ME, asked, connected, next, ok, on, refused, requested, server, until, wait_for,
};
use matty_api::ws::WsEvent;
use matty_store::{Store, posts};
use matty_sync::{ChangeSet, Command};
use serde_json::{Value, json};
use wiremock::matchers::{method, path_regex, query_param_is_missing};
use wiremock::{Mock, MockServer};

fn thread(last_reply_at: i64, last_viewed_at: i64, replies: i64, mentions: i64) -> Value {
    let root = json!({"id": "root1", "channel_id": "c1", "user_id": "ada", "root_id": "",
                      "create_at": 100, "update_at": 100, "message": "Plan?"});
    json!({"id": "root1", "reply_count": 2, "last_reply_at": last_reply_at,
           "last_viewed_at": last_viewed_at, "participants": [], "post": root,
           "unread_replies": replies, "unread_mentions": mentions})
}

/// `server`'s thread list is `thread` alone.
async fn listing(server: &MockServer, thread: &Value) {
    on(server, "GET", format!("users/{ME}/teams/t1/threads"))
        .answer(json!({"threads": [thread], "total": 1}))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn the_thread_list_loads_reads_and_unfollows() {
    let server = server().await;
    let thread = thread(300, 100, 2, 1);
    on(&server, "GET", format!("users/{ME}/teams/t1/threads"))
        .once(json!({
            "threads": [thread], "total": 1,
        }))
        .await;
    let mut read = thread.clone();
    read["unread_replies"] = json!(0);
    read["unread_mentions"] = json!(0);
    Mock::given(method("PUT"))
        .and(path_regex(format!(
            "^/api/v4/users/{ME}/teams/t1/threads/root1/read/[0-9]+$"
        )))
        .respond_with(ok(read))
        .expect(1)
        .mount(&server)
        .await;
    on(
        &server,
        "DELETE",
        format!("users/{ME}/teams/t1/threads/root1/following"),
    )
    .once(json!({"status": "OK"}))
    .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    let (threads, roots) = wait_for!(
        changes, ChangeSet::ThreadList { threads, roots, .. }
            if threads.len() == 1 => (threads, roots)
    );
    assert_eq!(
        (threads[0].unread_replies, threads[0].unread_mentions),
        (2, 1)
    );
    assert_eq!(roots[0].message, "Plan?");

    sync.send(Command::ReadThread {
        team_id: "t1".into(),
        root_id: "root1".into(),
    });
    wait_for!(
        changes, ChangeSet::ThreadList { threads, .. }
            if threads.len() == 1 && threads[0].unread_replies == 0
    );

    sync.send(Command::FollowThread {
        team_id: "t1".into(),
        root_id: "root1".into(),
        follow: false,
    });
    wait_for!(changes, ChangeSet::ThreadList { threads, .. } if threads.is_empty());
    // Both calls reach the server; the mocks check there was one of each.
    let read = async || {
        let paths = requested(&server).await;
        paths.iter().any(|path| path.contains("/root1/read/"))
    };
    assert!(until(read).await);
    assert!(until(async || asked(&server, "/root1/following").await).await);
}

/// With this computer's clock behind the server's, a thread is still read
/// up to its newest reply; the server would count it unread again.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_is_read_up_to_its_newest_reply_whatever_the_clock_says() {
    let server = server().await;
    let newest = 4_102_444_800_000_i64;
    let thread = thread(newest, 100, 1, 0);
    listing(&server, &thread).await;
    let mut read = thread.clone();
    read["unread_replies"] = json!(0);
    on(
        &server,
        "PUT",
        format!("users/{ME}/teams/t1/threads/root1/read/{}", newest + 1),
    )
    .once(read)
    .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    wait_for!(changes, ChangeSet::ThreadList { threads, .. } if threads.len() == 1);
    sync.send(Command::ReadThread {
        team_id: "t1".into(),
        root_id: "root1".into(),
    });
    assert!(until(async || asked(&server, &format!("/root1/read/{}", newest + 1)).await).await);
}

/// An unfollow the server refuses puts the thread back in the list.
#[tokio::test(flavor = "multi_thread")]
async fn a_refused_unfollow_is_undone() {
    let server = server().await;
    let thread = thread(300, 300, 0, 0);
    listing(&server, &thread).await;
    on(
        &server,
        "DELETE",
        format!("users/{ME}/teams/t1/threads/root1/following"),
    )
    .answer(refused(
        403,
        "api.context.permissions.app_error",
        "No permission.",
    ))
    .await;
    let (sync, changes) = connected(&server).await;
    let listed = |change: &ChangeSet, count: usize| matches!(change, ChangeSet::ThreadList { threads, .. } if threads.len() == count);
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    next(&changes, |c| listed(c, 1)).await;
    sync.send(Command::FollowThread {
        team_id: "t1".into(),
        root_id: "root1".into(),
        follow: false,
    });
    next(&changes, |c| listed(c, 0)).await;
    next(&changes, |c| listed(c, 1)).await;
}

/// "Mark as unread" reads the thread up to just before its newest reply,
/// as the web app does, and shows it unread at once (#1106).
#[tokio::test(flavor = "multi_thread")]
async fn mark_as_unread_reads_up_to_before_the_newest_reply() {
    let server = server().await;
    let thread = thread(300, 300, 0, 0);
    listing(&server, &thread).await;
    let mut unread = thread.clone();
    unread["last_viewed_at"] = json!(299);
    unread["unread_replies"] = json!(1);
    on(
        &server,
        "PUT",
        format!("users/{ME}/teams/t1/threads/root1/read/299"),
    )
    .once(ok(unread))
    .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    wait_for!(changes, ChangeSet::ThreadList { threads, .. } if threads.len() == 1);

    sync.send(Command::UnreadThread {
        team_id: "t1".into(),
        root_id: "root1".into(),
    });
    wait_for!(
        changes, ChangeSet::ThreadList { threads, .. }
            if threads.len() == 1 && threads[0].unread_replies == 1
    );
    assert!(until(async || asked(&server, "/root1/read/299").await).await);
}

/// The Threads list pages past the server's first page (#122): it says
/// more threads remain until a page comes back short.
#[tokio::test(flavor = "multi_thread")]
async fn the_thread_list_pages_until_a_short_page() {
    let server = server().await;
    let thread = |id: &str, at: i64| {
        json!({"id": id, "reply_count": 1, "last_reply_at": at, "last_viewed_at": at,
               "participants": [], "unread_replies": 0, "unread_mentions": 0,
               "post": {"id": id, "channel_id": "c1", "user_id": "ada", "root_id": "",
                        "create_at": at, "update_at": at, "message": id}})
    };
    on(&server, "GET", format!("users/{ME}/teams/t1/threads"))
        .and(query_param_is_missing("before"))
        .and(query_param_is_missing("unread"))
        .once(json!({
            "threads": [thread("new", 300)], "total": 2,
        }))
        .await;
    on(
        &server,
        "GET",
        format!("users/{ME}/teams/t1/threads?before=new&per_page=25"),
    )
    .once(json!({
        "threads": [thread("old", 100)], "total": 2,
    }))
    .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    wait_for!(
        changes, ChangeSet::ThreadList { threads, more: true, failed: false, .. }
            if threads.len() == 1
    );
    sync.send(Command::LoadMoreThreads {
        team_id: "t1".into(),
    });
    let threads = wait_for!(
        changes, ChangeSet::ThreadList { threads, more: false, .. }
            if threads.len() == 2 => threads
    );
    let ids: Vec<_> = threads.iter().map(|t| t.id.as_str()).collect();
    assert_eq!(ids, ["new", "old"]);
    // A short page was the last: nothing more to ask for.
    sync.send(Command::LoadMoreThreads {
        team_id: "t1".into(),
    });
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
}

/// A thread of the 70 that [`two_pages`] has. All are read but two that
/// mention the user: 5, and 64 on the second page.
fn numbered(i: i64) -> Value {
    let id = format!("root{i:02}");
    let unread = i64::from(i == 5 || i == 64);
    json!({"id": id, "reply_count": 1, "last_reply_at": 1000 - i, "last_viewed_at": 1,
           "participants": [], "unread_replies": unread, "unread_mentions": unread,
           "post": {"id": id, "channel_id": "c1", "user_id": "ada", "root_id": "",
                    "create_at": 100, "update_at": 100, "message": id}})
}

/// A team's threads 0 to 69, newest first, in pages of 60. None has changed.
async fn two_pages(server: &MockServer) {
    let list = |ids: Vec<i64>| {
        let threads: Vec<Value> = ids.into_iter().map(numbered).collect();
        json!({"threads": threads, "total": 70})
    };
    let route = format!("users/{ME}/teams/t1/threads");
    on(server, "GET", route.as_str())
        .and(query_param_is_missing("before"))
        .and(query_param_is_missing("unread"))
        .and(query_param_is_missing("since"))
        .answer(list((0..60).collect()))
        .await;
    on(server, "GET", format!("{route}?since=1"))
        .answer(list(Vec::new()))
        .await;
    on(server, "GET", format!("{route}?unread=true"))
        .once(list(vec![5, 64]))
        .await;
    on(server, "GET", format!("{route}?before=root59&per_page=25"))
        .answer(list((60..70).collect()))
        .await;
}

/// The badge counts the unread threads beyond the first page (#2794). They are
/// not in the list before those between them and the page are.
async fn badge_counts_all_pages(store: Store) {
    let server = common::server_with_config(json!({"CollapsedThreads": "always_on"})).await;
    two_pages(&server).await;
    let (sync, changes) = common::opened_over(store, &server);
    wait_for!(
        changes, ChangeSet::Unreads { teams }
            if teams.iter().any(|t| t.id == "t1" && t.mentions == 2)
    );
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    wait_for!(
        changes, ChangeSet::ThreadList { threads, unlisted, more: true, .. }
            if threads.len() == 60 && unlisted[..] == [("root64".to_owned(), 1)]
    );
    sync.send(Command::LoadMoreThreads {
        team_id: "t1".into(),
    });
    let (threads, roots) = wait_for!(
        changes, ChangeSet::ThreadList { threads, roots, unlisted, more: false, .. }
            if threads.len() == 70 && unlisted.is_empty() => (threads, roots)
    );
    assert!(threads.iter().map(|t| &t.id).is_sorted());
    assert_eq!(roots.len(), 70);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_cache_counts_unread_threads_beyond_the_first_page() {
    badge_counts_all_pages(Store::open_in_memory().unwrap()).await;
}

/// A cache from before this was counted gets them once.
#[tokio::test(flavor = "multi_thread")]
async fn an_older_cache_counts_unread_threads_beyond_its_list() {
    let store = Store::open_in_memory().unwrap();
    let listed: Vec<_> = (0..60)
        .map(|i| serde_json::from_value(numbered(i)).unwrap())
        .collect();
    posts::upsert_threads(store.conn(), "t1", &listed).unwrap();
    posts::set_cursor(store.conn(), &posts::threads_since_key("t1"), "1000").unwrap();
    posts::set_cursor(store.conn(), "me", ME).unwrap();
    badge_counts_all_pages(store).await;
}

/// One of those was unfollowed on another device while Matty was closed. No
/// answer says so, and it is not in the list to be seen.
#[tokio::test(flavor = "multi_thread")]
async fn an_unread_thread_unfollowed_elsewhere_stops_counting() {
    let server = common::server_with_config(json!({"CollapsedThreads": "always_on"})).await;
    let route = format!("users/{ME}/teams/t1/threads");
    on(&server, "GET", format!("{route}?unread=true"))
        .answer(json!({"threads": [numbered(5)], "total": 60}))
        .await;
    on(&server, "GET", route)
        .answer(json!({"threads": [], "total": 60}))
        .await;
    let store = Store::open_in_memory().unwrap();
    let thread = |i| serde_json::from_value(numbered(i)).unwrap();
    let conn = store.conn();
    posts::upsert_threads(conn, "t1", &[thread(5)]).unwrap();
    posts::set_unlisted_threads(conn, "t1", &[thread(64)], true).unwrap();
    posts::set_cursor(conn, &posts::threads_since_key("t1"), "1000").unwrap();
    posts::set_cursor(conn, "me", ME).unwrap();
    let (_sync, changes) = common::opened_over(store, &server);
    for mentions in [2, 1] {
        wait_for!(
            changes, ChangeSet::Unreads { teams }
                if teams.iter().any(|t| t.id == "t1" && t.mentions == mentions)
        );
    }
}

// #1917: a root can change without a separate thread_updated event.
#[tokio::test(flavor = "multi_thread")]
async fn editing_then_deleting_a_root_updates_the_open_thread_list() {
    use matty_api::models::Post;
    use matty_api::ws::WsEvent;

    let server = common::server_with_config(json!({"CollapsedThreads":"always_on"})).await;
    let mut root = Post {
        id: "root".into(),
        channel_id: "c1".into(),
        message: "Plan?".into(),
        ..Post::default()
    };
    common::get(
        "users/me/teams/t1/threads",
        json!({
            "threads": [{"id": "root", "post": root, "unread_replies": 1, "unread_mentions": 1}],
            "total": 1
        }),
    )
    .mount(&server)
    .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    let list = || next(&changes, |c| matches!(c, ChangeSet::ThreadList { .. }));
    wait_for!(changes, ChangeSet::ThreadList { threads, .. } if threads.len() == 1);

    root.message = "New plan".into();
    sync.send(Command::Event(Box::new(WsEvent::PostEdited(Box::new(
        root.clone(),
    )))));
    assert!(
        matches!(list().await, ChangeSet::ThreadList { roots, .. } if roots[0].message == "New plan")
    );

    root.delete_at = 20;
    sync.send(Command::Event(Box::new(WsEvent::PostDeleted(Box::new(
        root,
    )))));
    let badges = next(&changes, |c| matches!(c, ChangeSet::Unreads { .. })).await;
    assert!(
        matches!(badges, ChangeSet::Unreads { teams } if teams[0].mentions == 0 && !teams[0].has_unreads)
    );
    assert!(
        matches!(list().await, ChangeSet::ThreadList { threads, roots, .. } if threads.is_empty() && roots.is_empty())
    );
}

/// More followed threads changed than one answer holds: the next pages come
/// too, so none keeps an old count.
#[tokio::test(flavor = "multi_thread")]
async fn every_changed_thread_comes_however_many_there_are() {
    let changed = |range: std::ops::Range<i64>| -> Vec<Value> {
        let thread = |i: i64| {
            let id = format!("root{i:02}");
            json!({"id": id, "reply_count": 1, "last_reply_at": 1000 - i, "last_viewed_at": 1,
                   "participants": [], "unread_replies": 1, "unread_mentions": 0,
                   "post": {"id": id, "channel_id": "c1", "user_id": "ada", "root_id": "",
                            "create_at": 100 + i, "update_at": 100 + i, "message": id}})
        };
        range.map(thread).collect()
    };
    let server = server().await;
    let route = format!("users/{ME}/teams/t1/threads");
    on(&server, "GET", route.as_str())
        .and(query_param_is_missing("before"))
        .answer(json!({"threads": changed(0..60), "total": 61}))
        .await;
    on(&server, "GET", format!("{route}?before=root59&since=1"))
        .answer(json!({"threads": changed(60..61), "total": 61}))
        .await;
    let store = Store::open_in_memory().unwrap();
    let since = posts::threads_since_key("t1");
    posts::set_cursor(store.conn(), &since, "500").unwrap();
    let (sync, changes) = common::opened_over(store, &server);
    wait_for!(
        changes,
        ChangeSet::Connection(matty_sync::Connection::Loaded)
    );
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    wait_for!(changes, ChangeSet::ThreadList { threads, .. } if threads.len() == 61);
}

/// Asked for deleted threads, the server counts the deleted replies of the
/// others as unread. It is asked for the right count then.
#[tokio::test(flavor = "multi_thread")]
async fn a_deleted_reply_is_not_unread_after_a_reconnect() {
    let answer = |unread: i64| {
        json!({"threads": [{"id": "root", "reply_count": 1, "last_reply_at": 900,
            "last_viewed_at": 1, "participants": [], "unread_replies": unread,
            "unread_mentions": 0, "post": {"id": "root", "channel_id": "c1", "user_id": "ada",
            "root_id": "", "create_at": 100, "update_at": 100, "message": "root"}}], "total": 1})
    };
    let server = server().await;
    let route = format!("users/{ME}/teams/t1/threads?since=1");
    on(&server, "GET", route.as_str())
        .and(query_param_is_missing("deleted"))
        .answer(answer(1))
        .await;
    on(&server, "GET", format!("{route}&deleted=true"))
        .answer(answer(2))
        .await;
    let store = Store::open_in_memory().unwrap();
    let since = posts::threads_since_key("t1");
    posts::set_cursor(store.conn(), &since, "500").unwrap();
    let (sync, changes) = common::opened_over(store, &server);
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    let list = wait_for!(
        changes,
        ChangeSet::ThreadList { threads, .. } if !threads.is_empty() => threads
    );
    assert_eq!(list[0].unread_replies, 1);
}

/// A list that did not load says so and loads on Retry, rather than read as
/// following no threads.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_that_did_not_load_offers_to_try_again() {
    let server = server().await;
    common::request("GET", format!("users/{ME}/teams/t1/threads"))
        .respond_with(wiremock::ResponseTemplate::new(500))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    listing(&server, &thread(300, 100, 2, 1)).await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    wait_for!(
        changes,
        ChangeSet::ThreadList {
            more: true,
            failed: true,
            answered: false,
            ..
        }
    );
    sync.send(Command::LoadMoreThreads {
        team_id: "t1".into(),
    });
    wait_for!(
        changes,
        ChangeSet::ThreadList { threads, more: false, failed: false, answered: true, .. }
            if threads.len() == 1
    );
}

/// What this computer had shows first and says so, until the server answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_cached_list_says_when_the_server_has_answered() {
    let server = server().await;
    on(&server, "GET", format!("users/{ME}/teams/t1/threads"))
        .answer(json!({"threads": [], "total": 0}))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    let mut answers = Vec::new();
    while answers.last() != Some(&true) {
        let answered = wait_for!(changes, ChangeSet::ThreadList { answered, .. } => answered);
        answers.push(answered);
    }
    assert!(!answers[0]);
}

/// A thread that is not listed stays so when it is read, for the next page to
/// start where the list ends, and stops counting when it is unfollowed
/// elsewhere (#2794).
#[tokio::test(flavor = "multi_thread")]
async fn an_unlisted_thread_is_read_and_unfollowed_without_being_listed() {
    let server = common::server_with_config(json!({"CollapsedThreads": "always_on"})).await;
    let route = format!("users/{ME}/teams/t1/threads");
    let list = |ids: &[i64]| {
        let threads: Vec<Value> = ids.iter().copied().map(numbered).collect();
        json!({"threads": threads, "total": 70})
    };
    on(&server, "GET", format!("{route}?unread=true"))
        .answer(list(&[5, 64]))
        .await;
    on(&server, "GET", route.as_str())
        .answer(list(&[1, 2, 5]))
        .await;
    // A reply came as it was read.
    Mock::given(method("PUT"))
        .and(path_regex("threads/root64/read/"))
        .respond_with(ok(numbered(64)))
        .mount(&server)
        .await;
    let (sync, changes) = common::opened_over(Store::open_in_memory().unwrap(), &server);
    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    let follow = |following| {
        sync.send(Command::Event(Box::new(WsEvent::ThreadFollowChanged {
            thread_id: "root64".into(),
            following,
        })));
    };
    let unlisted = async |count| {
        wait_for!(
            changes, ChangeSet::ThreadList { threads, unlisted, .. }
                if threads.len() == 3 && unlisted.len() == count
        );
    };
    unlisted(1).await;
    follow(false);
    unlisted(0).await;
    follow(true);
    unlisted(1).await;
    sync.send(Command::ReadThread {
        team_id: "t1".into(),
        root_id: "root64".into(),
    });
    unlisted(0).await;
    unlisted(1).await;
    // Unfollowed elsewhere while the connection was down.
    on(&server, "GET", format!("{route}?unread=true"))
        .instead(list(&[5]))
        .await;
    sync.send(Command::Resync);
    unlisted(0).await;
}

/// The first answer counts a deleted reply as unread. It shows while the second
/// fails, and the next question is for the same threads again.
#[tokio::test(flavor = "multi_thread")]
async fn a_thread_shows_when_the_second_question_fails() {
    let server = server().await;
    let threads = format!("users/{ME}/teams/t1/threads?since=10000");
    let thread = |unread: i64| {
        json!({"threads": [{"id": "root", "reply_count": 1, "last_reply_at": 50_000,
            "last_viewed_at": 1, "participants": [], "unread_replies": unread,
            "unread_mentions": 0, "post": {"id": "root", "channel_id": "c1", "user_id": "ada",
            "root_id": "", "create_at": 100, "update_at": 100, "message": "root"}}], "total": 1})
    };
    on(&server, "GET", format!("{threads}&deleted=true"))
        .answer(thread(2))
        .await;
    let store = Store::open_in_memory().unwrap();
    posts::set_cursor(store.conn(), &posts::threads_since_key("t1"), "20000").unwrap();
    let (sync, changes) = common::opened_over(store, &server);
    let open = || {
        sync.send(Command::OpenThreadList {
            team_id: "t1".into(),
        });
    };
    let unread = async |wanted: i64| {
        let shown = async {
            loop {
                if let ChangeSet::ThreadList { threads, .. } = changes.recv().await.unwrap()
                    && threads.first().is_some_and(|t| t.unread_replies == wanted)
                {
                    break;
                }
            }
        };
        tokio::time::timeout(std::time::Duration::from_secs(5), shown)
            .await
            .unwrap_or_else(|_| panic!("the thread never had {wanted} unread"));
    };
    open();
    unread(2).await;
    on(&server, "GET", threads).answer(thread(1)).await;
    open();
    unread(1).await;
}
