//! A category folded while the server can't be reached stays folded, and the
//! server is told with the next load.

use std::path::Path;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use matty_api::ws::WsEvent;
use matty_model::sidebar::SidebarSection;
use matty_store::{Store, sidebar};
use matty_sync::{ChangeSet, Command, Connection, SyncHandle};
use serde_json::{Value, json};
use wiremock::{MockServer, Request, ResponseTemplate};

use crate::common::{self, asked, next, ok, on, sent, spawned_over, until, wait_for};

const CATEGORIES: &str = "users/me/teams/t1/channels/categories";

/// The server's one category, and how it answers a save.
struct Kept {
    category: Value,
    status: u16,
    delay: u64,
}

struct Server {
    mock: MockServer,
    kept: Arc<Mutex<Kept>>,
}

impl Server {
    async fn start(collapsed: bool) -> Self {
        let mock = common::server_unpooled().await;
        let kept = Arc::new(Mutex::new(Kept {
            category: json!({"id": "cat", "team_id": "t1", "type": "channels",
                "display_name": "Channels", "sorting": "alpha", "collapsed": collapsed,
                "channel_ids": ["c1", "new"]}),
            status: 200,
            delay: 0,
        }));
        let shown = kept.clone();
        on(&mock, "GET", CATEGORIES)
            .instead(move |_: &Request| {
                let category = shown.lock().unwrap().category.clone();
                ok(json!({"categories": [category], "order": ["cat"]}))
            })
            .await;
        let saved = kept.clone();
        on(&mock, "PUT", CATEGORIES)
            .instead(move |request: &Request| {
                let mut kept = saved.lock().unwrap();
                if kept.status == 200 {
                    let body: Value = serde_json::from_slice(&request.body).unwrap();
                    kept.category = body[0].clone();
                }
                ResponseTemplate::new(kept.status)
                    .set_body_json(json!([]))
                    .set_delay(Duration::from_millis(kept.delay))
            })
            .await;
        Self { mock, kept }
    }

    fn kept(&self) -> MutexGuard<'_, Kept> {
        self.kept.lock().unwrap()
    }

    /// Another device's change: the server has it and tells this one.
    fn changed_elsewhere(&self, sync: &SyncHandle, change: &Value) {
        let mut kept = self.kept();
        for (key, value) in change.as_object().unwrap() {
            kept.category[key] = value.clone();
        }
        let category = serde_json::from_value(kept.category.clone()).unwrap();
        let event = WsEvent::SidebarCategoryUpdated(vec![category]);
        sync.send(Command::Event(Box::new(event)));
    }

    async fn saves(&self) -> usize {
        sent(&self.mock, "PUT", CATEGORIES).await.len()
    }
}

fn collapsed(sections: &[SidebarSection]) -> bool {
    sections.iter().any(|section| section.collapsed)
}

fn stored(path: &Path) -> bool {
    let store = Store::open(path).unwrap();
    let category = sidebar::category(store.conn(), "cat").unwrap();
    category.unwrap().collapsed
}

async fn loaded(changes: &async_channel::Receiver<ChangeSet>) {
    next(changes, |change| {
        matches!(change, ChangeSet::Connection(Connection::Loaded))
    })
    .await;
}

/// A new session over the cache, once it loaded.
async fn launch(path: &Path, server: &Server) -> (SyncHandle, async_channel::Receiver<ChangeSet>) {
    let (sync, changes) = spawned_over(Store::open(path).unwrap(), &server.mock);
    loaded(&changes).await;
    (sync, changes)
}

/// Long enough for everything asked for to be answered.
async fn settled() {
    tokio::time::sleep(Duration::from_millis(300)).await;
}

fn fold(sync: &SyncHandle, collapsed: bool) {
    sync.send(Command::CollapseCategory {
        category_id: "cat".into(),
        collapsed,
    });
}

fn refused(change: &ChangeSet) -> bool {
    matches!(change, ChangeSet::Failed(error) if error.action() == Some("change category"))
}

/// Loads the account, then folds or opens the category with no session.
async fn offline(path: &Path, want: bool) {
    launch(path, &Server::start(!want).await).await;
    let sync = matty_sync::spawn_at(path.to_owned(), None).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::ShowCache);
    fold(&sync, want);
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if collapsed(&sections) == want);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_category_folded_or_opened_offline_is_on_the_server_too() {
    for want in [true, false] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        offline(&path, want).await;

        let server = Server::start(!want).await;
        let session = launch(&path, &server).await;
        assert_eq!(stored(&path), want, "the load does not undo it");
        assert!(until(async || server.saves().await == 1).await);
        settled().await;
        drop(session);

        // The server has it: nothing more to say, and what another device
        // does then counts here.
        for on_server in [want, !want] {
            let server = Server::start(on_server).await;
            let _session = launch(&path, &server).await;
            settled().await;
            assert_eq!((stored(&path), server.saves().await), (on_server, 0));
        }
    }
}

/// The save is made on the category as the server has it by then, not as the
/// load found it.
#[tokio::test(flavor = "multi_thread")]
async fn a_change_made_elsewhere_during_the_load_stays() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    offline(&path, true).await;

    let server = Server::start(false).await;
    let channels = json!([{"id": "c1", "team_id": "t1", "type": "O", "name": "c1"}]);
    on(&server.mock, "GET", "users/me/teams/t1/channels")
        .instead(ok(channels).set_delay(Duration::from_millis(500)))
        .await;
    let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server.mock);
    assert!(until(async || asked(&server.mock, CATEGORIES).await).await);
    settled().await;
    let renamed = json!({"display_name": "Renamed", "channel_ids": ["c1"]});
    server.changed_elsewhere(&sync, &renamed);
    loaded(&changes).await;
    assert!(until(async || server.saves().await == 1).await);
    let category = &server.kept().category;
    assert_eq!(category["display_name"], "Renamed");
    assert_eq!(category["channel_ids"], json!(["c1"]));
    assert_eq!(category["collapsed"], true);
}

/// A fold the server could not save stays through a change to the rest of
/// the category, and goes with the next load. Once the server has it, what
/// another device does is newer.
#[tokio::test(flavor = "multi_thread")]
async fn a_fold_the_server_did_not_get_is_told_again() {
    for folded_elsewhere_too in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let server = Server::start(false).await;
        let (sync, changes) = launch(&path, &server).await;
        server.kept().status = 503;
        fold(&sync, true);
        assert!(until(async || server.saves().await == 1).await);
        settled().await;
        // It lasts, so the user hears of no failure.
        while let Ok(change) = changes.try_recv() {
            assert!(!refused(&change), "{change:?}");
        }
        server.kept().status = 200;

        if folded_elsewhere_too {
            server.changed_elsewhere(&sync, &json!({"collapsed": true}));
            server.changed_elsewhere(&sync, &json!({"collapsed": false}));
        } else {
            server.changed_elsewhere(&sync, &json!({"display_name": "Renamed"}));
        }
        let want = !folded_elsewhere_too;
        assert!(until(async || stored(&path) == want).await);
        settled().await;
        assert_eq!(stored(&path), want);
        sync.send(Command::Resync);
        assert!(until(async || server.kept().category["collapsed"] == want).await);
        settled().await;
        assert_eq!(server.kept().category["collapsed"], want);
    }
}

/// Folded, opened and folded while the server is slow: its answers to the
/// first two do not show, nor do they stand for the third.
#[tokio::test(flavor = "multi_thread")]
async fn the_last_of_several_folds_counts() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let server = Server::start(false).await;
    let (sync, _changes) = launch(&path, &server).await;
    server.kept().delay = 200;
    for want in [true, false, true] {
        fold(&sync, want);
    }
    assert!(until(async || server.saves().await == 2).await);
    assert!(stored(&path), "the first answer");
    server.kept().status = 503;
    settled().await;
    assert!(stored(&path), "the second answer");

    server.kept().status = 200;
    sync.send(Command::Resync);
    assert!(until(async || server.kept().category["collapsed"] == true).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_fold_the_server_refuses_is_not_told_for_ever() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    let server = Server::start(false).await;
    server.kept().status = 400;
    {
        let (sync, changes) = launch(&path, &server).await;
        fold(&sync, true);
        next(&changes, refused).await;
    }
    let _session = launch(&path, &server).await;
    settled().await;
    assert_eq!(server.saves().await, 1);
}
