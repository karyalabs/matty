//! Drafts changed while the server can't be reached: it is told with the next
//! load, unless they were changed on another device since.

use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering::SeqCst};
use std::time::Duration;

use matty_api::models::{Channel, Draft, Team};
use matty_api::ws::WsEvent;
use matty_store::{Store, posts, sidebar, unsent};
use matty_sync::{ChangeSet, Command, Connection};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer, Request, ResponseTemplate, matchers};

use crate::common::{
    ME, next, ok, on, sent, server_with_config, spawned_over, times_asked, until, wait_for,
};

/// Later than any clock here.
const LATER: i64 = 9_000_000_000_000;

fn delete() -> String {
    format!("users/{ME}/channels/c1/drafts")
}

/// A cache with channel c1 and the draft "old" the server has too.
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
        ..Channel::default()
    };
    sidebar::upsert_channels(conn, &[channel]).unwrap();
    let draft = Draft {
        channel_id: "c1".into(),
        message: "old".into(),
        update_at: 1000,
        ..Draft::default()
    };
    posts::upsert_draft(conn, &draft).unwrap();
    path
}

fn on_server(message: &str, update_at: i64) -> Value {
    json!([{"user_id": ME, "channel_id": "c1", "root_id": "", "message": message,
            "create_at": 1, "update_at": update_at}])
}

/// A server that syncs drafts and has `drafts`.
async fn server(drafts: Value) -> MockServer {
    let server = server_with_config(json!({"AllowSyncedDrafts": "true"})).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .answer(drafts)
        .await;
    on(&server, "POST", "drafts").answer(json!({})).await;
    on(&server, "DELETE", delete())
        .answer(json!({"status": "OK"}))
        .await;
    server
}

fn save(message: &str) -> Command {
    Command::SaveDraft {
        channel_id: "c1".into(),
        root_id: String::new(),
        message: message.into(),
        file_ids: Vec::new(),
    }
}

/// Changes the draft with no session, as with no network at launch.
async fn offline(path: &Path, message: &str) {
    let sync = matty_sync::spawn_at(path.to_owned(), None).unwrap();
    let changes = sync.subscribe();
    sync.send(save(message));
    wait_for!(
        changes,
        ChangeSet::Draft {
            saved_here: true,
            ..
        }
    );
}

fn kept(path: &Path) -> usize {
    let store = Store::open(path).unwrap();
    unsent::kept_drafts(store.conn()).unwrap().len()
}

fn stored(path: &Path) -> Option<String> {
    let store = Store::open(path).unwrap();
    let draft = posts::draft(store.conn(), "c1", "").unwrap();
    draft.map(|draft| draft.message)
}

/// The messages of the drafts the server was told to keep.
async fn saved(server: &MockServer) -> Vec<String> {
    let bodies = sent(server, "POST", "/drafts").await;
    bodies
        .iter()
        .map(|body| body["message"].as_str().unwrap_or_default().to_owned())
        .collect()
}

async fn loaded(changes: &async_channel::Receiver<ChangeSet>) {
    next(changes, |change| {
        matches!(change, ChangeSet::Connection(Connection::Loaded))
    })
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_edited_offline_reaches_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, "new").await;
    assert_eq!(kept(&path), 1);

    let server = server(on_server("old", 1000)).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    assert!(until(async || kept(&path) == 0).await);
    assert_eq!(saved(&server).await, ["new"]);
    assert_eq!(stored(&path).as_deref(), Some("new"));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_started_offline_reaches_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, "new").await;
    let server = server(json!([])).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    assert!(until(async || kept(&path) == 0).await);
    assert_eq!(saved(&server).await, ["new"]);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_cleared_offline_does_not_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, "").await;

    let server = server(on_server("old", 1000)).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    let mut back = false;
    loop {
        match next(&changes, |_| true).await {
            ChangeSet::Draft { draft, .. } => back |= draft.is_some(),
            ChangeSet::Connection(Connection::Loaded) => break,
            _ => {}
        }
    }
    assert!(!back, "the cleared draft showed again");
    assert!(until(async || kept(&path) == 0).await);
    assert_eq!(sent(&server, "DELETE", &delete()).await.len(), 1);
    assert_eq!(stored(&path), None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_changed_elsewhere_since_wins() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, "new").await;

    let server = server(on_server("from the phone", LATER)).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    assert_eq!(saved(&server).await, [""; 0]);
    assert_eq!(stored(&path).as_deref(), Some("from the phone"));
    assert_eq!(kept(&path), 0);
}

/// The network dropped the save in the middle of a session: the next catch-up
/// tells it again, and the text stays.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_whose_save_failed_is_told_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = server_with_config(json!({"AllowSyncedDrafts": "true"})).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .answer(on_server("old", 1000))
        .await;
    Mock::given(matchers::method("POST"))
        .and(matchers::path("/api/v4/drafts"))
        .respond_with(ResponseTemplate::new(503))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    on(&server, "POST", "drafts").answer(json!({})).await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    sync.send(save("new"));
    assert!(until(async || saved(&server).await.len() == 1).await);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(kept(&path), 1);

    sync.send(Command::Resync);
    assert!(until(async || saved(&server).await == ["new", "new"]).await);
    assert!(until(async || kept(&path) == 0).await);
    assert_eq!(stored(&path).as_deref(), Some("new"));
}

/// Turned off in the settings, drafts stay on this device whatever happens.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_edited_offline_stays_here_when_drafts_are_not_synced() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, "new").await;
    let server = server_with_config(json!({"AllowSyncedDrafts": "false"})).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    let asked = crate::common::requested(&server).await;
    assert!(
        !asked.iter().any(|path| path.contains("drafts")),
        "{asked:?}"
    );
}

/// The server gives a save its own time when it gets it, which can be after
/// the user typed on or cleared the draft: that copy is no newer, whether its
/// answer came or not.
#[tokio::test(flavor = "multi_thread")]
async fn an_own_save_that_was_slow_does_not_win_over_what_came_after() {
    let mut tries = Vec::new();
    for answered in [true, false] {
        for (then, relaunch) in [("hello world", false), ("", false), ("hello world", true)] {
            tries.push(async move {
                let kept = after_a_slow_save(answered, then, relaunch).await;
                assert_eq!(kept, then, "answered {answered}, relaunch {relaunch}");
            });
        }
    }
    futures_util::future::join_all(tries).await;
}

/// The draft here once "hello" was saved slowly, `then` was not, and the
/// server's drafts were read again.
async fn after_a_slow_save(answered: bool, then: &str, relaunch: bool) -> String {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = server_with_config(json!({"AllowSyncedDrafts": "true"})).await;
    let saved_at = Arc::new(AtomicI64::new(0));
    let stamp = saved_at.clone();
    on(&server, "POST", "drafts")
        .answer(move |request: &Request| {
            let body: Value = serde_json::from_slice(&request.body).unwrap();
            if body["message"] != "hello" || stamp.load(SeqCst) > 0 {
                return ResponseTemplate::new(503);
            }
            // On its way for most of the wait.
            let at = posts::now_ms() + 350;
            stamp.store(at, SeqCst);
            let status = if answered { 201 } else { 502 };
            ResponseTemplate::new(status)
                .set_body_json(json!({"message": "hello", "update_at": at}))
                .set_delay(Duration::from_millis(400))
        })
        .await;
    on(&server, "DELETE", delete())
        .answer(ResponseTemplate::new(503))
        .await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .answer(move |_: &Request| match saved_at.load(SeqCst) {
            0 => ok(json!([])),
            at => ok(on_server("hello", at)),
        })
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    sync.send(save("hello"));
    tokio::time::sleep(Duration::from_millis(100)).await;
    sync.send(save(then));
    tokio::time::sleep(Duration::from_millis(600)).await;
    let _next = if relaunch {
        drop(sync);
        let next = spawned_over(Store::open(&path).unwrap(), &server);
        loaded(&next.1).await;
        Some(next)
    } else {
        sync.send(Command::Resync);
        tokio::time::sleep(Duration::from_millis(300)).await;
        None
    };
    stored(&path).unwrap_or_default()
}

/// The draft's message is sent while the drafts load: the list from before
/// that does not bring it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_cleared_during_the_load_does_not_come_back() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = server(json!([])).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .instead(ok(on_server("old", 1000)).set_delay(Duration::from_millis(600)))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    assert!(until(async || times_asked(&server, "teams/t1/drafts").await == 1).await);
    sync.send(save(""));
    assert!(until(async || !sent(&server, "DELETE", &delete()).await.is_empty()).await);
    loaded(&changes).await;
    assert_eq!(stored(&path), None);
}

/// The answer to a save was lost, and then its message was sent from the
/// phone: nothing was typed here since, so the draft goes here too.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_sent_elsewhere_goes_though_its_save_was_not_answered() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = server(json!([])).await;
    on(&server, "POST", "drafts")
        .instead(ResponseTemplate::new(502))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    sync.send(save("new"));
    assert!(until(async || !saved(&server).await.is_empty()).await);
    let theirs = Draft {
        channel_id: "c1".into(),
        message: "new".into(),
        update_at: LATER,
        ..Draft::default()
    };
    sync.send(Command::Event(Box::new(WsEvent::DraftDeleted(theirs))));
    assert!(until(async || stored(&path).is_none()).await);
    assert_eq!(kept(&path), 0);
}

/// A catch-up while a save is on its way leaves that one to its answer.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_on_its_way_is_not_sent_twice() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = server_with_config(json!({"AllowSyncedDrafts": "true"})).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .answer(on_server("old", 1000))
        .await;
    on(&server, "POST", "drafts")
        .answer(ok(json!({})).set_delay(Duration::from_millis(600)))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    sync.send(save("new"));
    sync.send(Command::Resync);
    assert!(until(async || times_asked(&server, "teams/t1/drafts").await == 2).await);
    assert!(until(async || kept(&path) == 0).await);
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(saved(&server).await, ["new"]);
    assert_eq!(stored(&path).as_deref(), Some("new"));
}

/// The user is not in the draft's channel any more: it is let go, rather
/// than asked about at every catch-up.
#[tokio::test(flavor = "multi_thread")]
async fn a_draft_of_a_channel_left_since_is_let_go() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    {
        let store = Store::open(&path).unwrap();
        let draft = Draft {
            channel_id: "gone".into(),
            message: "new".into(),
            ..Draft::default()
        };
        let kept = unsent::KeptDraft::new(&draft, None, None);
        unsent::keep_draft(store.conn(), &kept).unwrap();
    }
    let server = server(json!([])).await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    sync.send(Command::Resync);
    assert!(until(async || kept(&path) == 0).await);
}

/// With this computer's clock behind the server's, the copy a change was made
/// on looks newer than the change. It still is the older one.
#[tokio::test(flavor = "multi_thread")]
async fn a_clock_that_is_behind_does_not_bring_the_old_text_back() {
    for then in ["next", ""] {
        let dir = tempfile::tempdir().unwrap();
        let path = cache(dir.path());
        {
            let store = Store::open(&path).unwrap();
            posts::draft_saved(store.conn(), "c1", "", 1000, LATER).unwrap();
        }
        for message in ["", then] {
            offline(&path, message).await;
        }
        let server = server(on_server("old", LATER)).await;
        let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        loaded(&changes).await;
        assert_eq!(stored(&path).unwrap_or_default(), then);
        assert!(until(async || kept(&path) == 0).await);
    }
}

/// A socket that resumes brings what the other devices did before the draft
/// was changed here: that change stays until the server has it.
#[tokio::test(flavor = "multi_thread")]
async fn a_late_event_does_not_undo_a_change_made_since() {
    let theirs = || Draft {
        channel_id: "c1".into(),
        message: "old".into(),
        update_at: 1000,
        ..Draft::default()
    };
    for (here, event) in [
        ("", WsEvent::DraftUpdated(theirs())),
        ("new", WsEvent::DraftDeleted(theirs())),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let path = cache(dir.path());
        let server = server(on_server("old", 1000)).await;
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        loaded(&changes).await;
        for verb in ["POST", "DELETE"] {
            Mock::given(matchers::method(verb))
                .and(matchers::path_regex("/drafts$"))
                .respond_with(ResponseTemplate::new(503))
                .up_to_n_times(1)
                .with_priority(1)
                .mount(&server)
                .await;
        }
        sync.send(save(here));
        sync.send(Command::Event(Box::new(event)));
        let verb = if here.is_empty() { "DELETE" } else { "POST" };
        assert!(until(async || sent(&server, verb, "/drafts").await.len() == 1).await);
        tokio::time::sleep(Duration::from_millis(200)).await;
        assert_eq!(stored(&path).unwrap_or_default(), here);
        sync.send(Command::Resync);
        assert!(until(async || kept(&path) == 0).await);
        assert_eq!(stored(&path).unwrap_or_default(), here);
        assert_eq!(sent(&server, verb, "/drafts").await.len(), 2);
    }
}

/// The same with a clock behind the server's, and more typed after, whose
/// save fails: the list from before all that is still an old one.
#[tokio::test(flavor = "multi_thread")]
async fn a_list_from_before_does_not_win_over_a_failed_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    {
        let store = Store::open(&path).unwrap();
        posts::draft_saved(store.conn(), "c1", "", 1000, LATER).unwrap();
    }
    let server = server(json!([])).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .instead(ok(on_server("old", LATER)).set_delay(Duration::from_millis(900)))
        .await;
    on(&server, "POST", "drafts")
        .instead(ResponseTemplate::new(503))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    assert!(until(async || times_asked(&server, "teams/t1/drafts").await == 1).await);
    sync.send(save(""));
    assert!(until(async || !sent(&server, "DELETE", &delete()).await.is_empty()).await);
    assert!(until(async || kept(&path) == 0).await);
    sync.send(save("typed"));
    assert!(until(async || !saved(&server).await.is_empty()).await);
    loaded(&changes).await;
    assert_eq!(stored(&path).as_deref(), Some("typed"));
    assert_eq!(kept(&path), 1);
}

/// This computer's clock is ahead of the server's: what the phone writes after
/// a save from here is still the newer text.
#[tokio::test(flavor = "multi_thread")]
async fn a_clock_that_is_ahead_does_not_hide_the_phones_edit() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    let server = server(json!([])).await;
    on(&server, "POST", "drafts")
        .instead(json!({"channel_id": "c1", "message": "here", "update_at": 5000}))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    sync.send(save("here"));
    assert!(until(async || !saved(&server).await.is_empty() && kept(&path) == 0).await);
    let phone = Draft {
        user_id: ME.into(),
        channel_id: "c1".into(),
        message: "phone".into(),
        update_at: 6000,
        ..Draft::default()
    };
    sync.send(Command::Event(Box::new(WsEvent::DraftUpdated(phone))));
    assert!(until(async || stored(&path).as_deref() == Some("phone")).await);
    // An echo of the save here, late, does not undo it.
    let echo = Draft {
        user_id: ME.into(),
        channel_id: "c1".into(),
        message: "here".into(),
        update_at: 5000,
        ..Draft::default()
    };
    sync.send(Command::Event(Box::new(WsEvent::DraftUpdated(echo))));
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert_eq!(stored(&path).as_deref(), Some("phone"));
}
