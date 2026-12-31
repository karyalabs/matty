//! Starting from a database file, showing the cache offline, signing out,
//! and the I/O thread the app uses before a session exists.

use crate::common;
use std::time::Duration;

use crate::common::{connect, next, on, server, wait_for};
use matty_api::Client;
use matty_api::ws::ConnectionState;
use matty_sync::{ChangeSet, Command, Connection};

use wiremock::ResponseTemplate;

fn sidebar_shows_c1(change: &ChangeSet) -> bool {
    matches!(change, ChangeSet::Sidebar { team_id, sections }
        if team_id == "t1" && sections.iter().any(|s| s.channels.iter().any(|c| c.id == "c1")))
}

#[tokio::test(flavor = "multi_thread")]
async fn the_cache_shows_offline_from_the_database_file() {
    let server = server().await;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    {
        let sync = matty_sync::spawn_at(path.clone(), None).unwrap();
        let changes = sync.subscribe();
        sync.send(connect(&server));
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
    }
    // Let the first engine close the database.
    tokio::time::sleep(Duration::from_millis(300)).await;
    let before = server.received_requests().await.unwrap().len();

    let sync = matty_sync::spawn_at(path, None).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::ShowCache);
    next(&changes, sidebar_shows_c1).await;
    let teams = wait_for!(changes, ChangeSet::Unreads { teams } => teams);
    assert_eq!(
        teams.iter().map(|t| t.id.as_str()).collect::<Vec<_>>(),
        ["t1"]
    );
    assert_eq!(
        server.received_requests().await.unwrap().len(),
        before,
        "showing the cache made requests"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_database_that_will_not_open_still_gives_a_running_engine() {
    let dir = tempfile::tempdir().unwrap();
    // A directory is not a database.
    let sync = matty_sync::spawn_at(dir.path().to_path_buf(), None).unwrap();
    let changes = sync.subscribe();
    sync.send(Command::SignOut);
    wait_for!(changes, ChangeSet::Connection(Connection::SignedOut));
}

/// A file that is no database any more is put aside and a new one begun:
/// with the cache in memory instead, what is typed in every later run was
/// gone when Matty quit, and nothing ever showed while offline.
#[tokio::test(flavor = "multi_thread")]
async fn a_damaged_database_is_replaced_and_keeps_what_is_written_next() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("account.sqlite");
    std::fs::write(&path, vec![0xA5; 10_000]).unwrap();
    {
        let sync = matty_sync::spawn_at(path.clone(), None).unwrap();
        let changes = sync.subscribe();
        sync.send(Command::SaveDraft {
            channel_id: "c1".into(),
            root_id: String::new(),
            message: "half a thought".into(),
            file_ids: Vec::new(),
        });
        wait_for!(changes, ChangeSet::Draft { .. });
    }
    let saved = async || {
        matty_store::Store::open(&path)
            .and_then(|store| matty_store::posts::draft(store.conn(), "c1", ""))
            .is_ok_and(|draft| draft.is_some_and(|draft| draft.message == "half a thought"))
    };
    assert!(common::until(saved).await, "the draft is not on the disk");
    assert_eq!(
        std::fs::read(matty_store::damaged_copy(&path)).unwrap(),
        vec![0xA5; 10_000]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_ends_the_session_on_the_server() {
    let server = server().await;
    on(&server, "POST", "users/logout")
        .once(serde_json::json!({"status": "OK"}))
        .await;
    let (sync, changes) = common::connected(&server).await;
    sync.send(Command::SignOut);
    wait_for!(changes, ChangeSet::Connection(Connection::SignedOut));
}

#[tokio::test(flavor = "multi_thread")]
async fn signing_out_finishes_when_the_server_cannot_be_reached() {
    let server = server().await;
    on(&server, "POST", "users/logout")
        .answer(ResponseTemplate::new(500))
        .await;
    let (sync, changes) = common::connected(&server).await;
    sync.send(Command::SignOut);
    wait_for!(changes, ChangeSet::Connection(Connection::SignedOut));
}

#[test]
fn io_runs_futures_for_a_caller_without_tokio() {
    let answer = matty_sync::io::run(async {
        tokio::time::sleep(Duration::from_millis(10)).await;
        42
    });
    assert_eq!(answer.recv_blocking().unwrap(), 42);
    let pinged =
        matty_sync::io::run(async { Client::new("http://127.0.0.1:9").unwrap().ping().await });
    assert!(pinged.recv_blocking().unwrap().is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_token_says_the_session_expired() {
    let server = wiremock::MockServer::start().await;
    wiremock::Mock::given(wiremock::matchers::any())
        .respond_with(common::refused(
            401,
            "api.context.session_expired.app_error",
            "Invalid or expired session",
        ))
        .mount(&server)
        .await;
    let (_sync, changes) = common::spawned(&server);
    wait_for!(changes, ChangeSet::Connection(Connection::Expired));
}

/// A proxy or an access gateway in front of the server refuses requests too.
/// Only Mattermost ends a session, so the engine asks again until it answers.
#[tokio::test(flavor = "multi_thread")]
async fn a_refusal_that_is_not_mattermosts_does_not_end_the_session() {
    let server = server().await;
    wiremock::Mock::given(wiremock::matchers::any())
        .respond_with(ResponseTemplate::new(401).set_body_string("Sign in to the network"))
        .with_priority(1)
        .up_to_n_times(8)
        .mount(&server)
        .await;
    let (_sync, changes) = common::spawned(&server);
    let mut socket_waits = false;
    let ended = async {
        loop {
            match changes.recv().await.unwrap() {
                ChangeSet::Connection(Connection::Loaded) if socket_waits => break false,
                ChangeSet::Connection(Connection::Socket(ConnectionState::Reconnecting {
                    ..
                })) => socket_waits = true,
                ChangeSet::Connection(
                    Connection::Expired | Connection::Socket(ConnectionState::Unauthorized),
                ) => break true,
                _ => {}
            }
        }
    };
    let ended = tokio::time::timeout(Duration::from_secs(15), ended).await;
    assert!(!ended.expect("the account never loaded"));
}
