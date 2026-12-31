//! A category folded while the server can't be reached stays folded, and the
//! server is told with the next load.

use std::path::Path;
use std::time::Duration;

use matty_model::sidebar::SidebarSection;
use matty_store::{Store, sidebar};
use matty_sync::{ChangeSet, Command, Connection};
use serde_json::{Value, json};
use wiremock::{MockServer, ResponseTemplate};

use crate::common::{self, next, on, sent, spawned_over, until, wait_for};

const CATEGORIES: &str = "users/me/teams/t1/channels/categories";

/// The server's one category, with a channel this computer has not seen in it.
fn categories(collapsed: bool) -> Value {
    json!({"categories": [{"id": "cat", "team_id": "t1", "type": "channels",
        "display_name": "Channels", "collapsed": collapsed, "channel_ids": ["c1", "new"]}],
        "order": ["cat"]})
}

async fn server(collapsed: bool) -> MockServer {
    let server = common::server_unpooled().await;
    on(&server, "GET", CATEGORIES)
        .instead(categories(collapsed))
        .await;
    on(&server, "PUT", CATEGORIES).answer(json!([])).await;
    server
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

/// Loads the account into `path`, then folds the category with no session.
async fn folded_offline(path: &Path) {
    {
        let server = server(false).await;
        let (_sync, changes) = spawned_over(Store::open(path).unwrap(), &server);
        loaded(&changes).await;
    }
    let sync = matty_sync::spawn_at(path.to_owned(), None).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::ShowCache);
    sync.send(Command::CollapseCategory {
        category_id: "cat".into(),
        collapsed: true,
    });
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if collapsed(&sections));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_category_folded_offline_is_folded_on_the_server_too() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    folded_offline(&path).await;

    {
        let server = server(false).await;
        let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        loaded(&changes).await;
        assert!(stored(&path), "the load does not open it");
        assert!(until(async || !sent(&server, "PUT", CATEGORIES).await.is_empty()).await);
        let saved = &sent(&server, "PUT", CATEGORIES).await[0][0];
        assert_eq!(saved["collapsed"], true);
        assert_eq!(
            saved["channel_ids"],
            json!(["c1", "new"]),
            "the rest is as the server has it"
        );
    }

    // The server has it: nothing more to say, and opening it on another
    // device opens it here.
    for on_server in [true, false] {
        let server = server(on_server).await;
        let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        loaded(&changes).await;
        tokio::time::sleep(Duration::from_millis(100)).await;
        assert_eq!(stored(&path), on_server);
        assert_eq!(sent(&server, "PUT", CATEGORIES).await, Vec::<Value>::new());
    }
}

/// An answer from before the fold does not undo it, and a
/// fold it did not get waits for the next load.
#[tokio::test(flavor = "multi_thread")]
async fn a_fold_the_server_did_not_get_is_told_again() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    {
        let server = server(false).await;
        on(&server, "PUT", CATEGORIES)
            .instead(ResponseTemplate::new(503))
            .await;
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        loaded(&changes).await;
        sync.send(Command::CollapseCategory {
            category_id: "cat".into(),
            collapsed: true,
        });
        wait_for!(changes, ChangeSet::Failed(error) if error.action() == Some("change category"));
    }
    let server = server(false).await;
    let (_sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
    loaded(&changes).await;
    assert!(until(async || !sent(&server, "PUT", CATEGORIES).await.is_empty()).await);
    // Its answer still has it open here, as one from before the write would.
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(stored(&path));
    assert_eq!(sent(&server, "PUT", CATEGORIES).await.len(), 1);
}
