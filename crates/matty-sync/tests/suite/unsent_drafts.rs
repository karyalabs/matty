//! Drafts changed while the server can't be reached: it is told with the next
//! load, unless they were changed on another device since.

use std::path::{Path, PathBuf};
use std::time::Duration;

use matty_api::models::{Channel, Draft, Team};
use matty_store::{Store, posts, sidebar, unsent};
use matty_sync::{ChangeSet, Command, Connection};
use serde_json::{Value, json};
use wiremock::{Mock, MockServer, ResponseTemplate, matchers};

use crate::common::{ME, next, on, sent, server_with_config, spawned_over, until, wait_for};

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
    assert_eq!(saved(&server).await, ["new"]);
    assert_eq!(stored(&path).as_deref(), Some("new"));
    assert_eq!(kept(&path), 0);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_draft_started_offline_reaches_the_server() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path());
    offline(&path, "new").await;
    let server = server(json!([])).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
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
