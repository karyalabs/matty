//! Features a server can lack or turn off are skipped, not called and
//! failed (#199): one test per gate in `ServerCapabilities`.

use std::time::Duration;

use crate::common::{
    ME, asked, connect, connected, made, next, on, requested, server_with_config, spawned, until,
    wait_for,
};
use matty_sync::{ChangeSet, Command};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn custom_emoji_are_not_listed_when_the_server_has_them_off() {
    let server = server_with_config(json!({"EnableCustomEmoji": "false"})).await;
    let (_sync, _changes) = connected(&server).await;
    assert!(
        !requested(&server)
            .await
            .iter()
            .any(|p| p == "/api/v4/emoji")
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn custom_emoji_are_listed_when_the_server_has_them_on() {
    let server = server_with_config(json!({"EnableCustomEmoji": "true"})).await;
    // The list comes before the load reports it is done.
    let (_sync, _changes) = connected(&server).await;
    assert!(
        requested(&server)
            .await
            .iter()
            .any(|p| p == "/api/v4/emoji")
    );
}

fn save_draft() -> Command {
    Command::SaveDraft {
        channel_id: "c1".into(),
        root_id: String::new(),
        message: "half a thought".into(),
        file_ids: Vec::new(),
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn drafts_stay_on_this_device_when_the_server_does_not_sync_them() {
    // Older servers lack synced drafts and an admin can turn them off;
    // either way the drafts endpoints must not be called.
    let server = server_with_config(json!({"AllowSyncedDrafts": "false"})).await;
    let (sync, changes) = connected(&server).await;
    sync.send(save_draft());
    let draft = wait_for!(changes, ChangeSet::Draft { draft, .. } => draft);
    assert_eq!(draft.unwrap().message, "half a thought");
    tokio::time::sleep(Duration::from_millis(300)).await;
    let paths = requested(&server).await;
    assert!(
        !paths.iter().any(|p| p.contains("drafts")),
        "called {paths:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn drafts_are_saved_to_the_server_when_it_syncs_them() {
    let server = server_with_config(json!({"AllowSyncedDrafts": "true"})).await;
    on(&server, "POST", "drafts")
        .once(made(json!({
            "user_id": ME, "channel_id": "c1", "root_id": "",
            "message": "half a thought", "create_at": 1, "update_at": 1
        })))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(save_draft());
    next(&changes, |c| matches!(c, ChangeSet::Draft { .. })).await;
    assert!(until(async || asked(&server, "/api/v4/drafts").await).await);
}

#[tokio::test(flavor = "multi_thread")]
async fn drafts_on_the_server_load_on_connect_when_it_syncs_them() {
    let server = server_with_config(json!({"AllowSyncedDrafts": "true"})).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .once(json!([{
            "user_id": ME, "channel_id": "c1", "root_id": "r1",
            "message": "from the web app", "file_ids": ["f1"],
            "create_at": 1, "update_at": 2
        }]))
        .await;
    let (_sync, changes) = spawned(&server);
    let (channel_id, root_id, draft) = wait_for!(
        changes, ChangeSet::Draft { channel_id, root_id, draft, .. } => (channel_id, root_id, draft)
    );
    assert_eq!((channel_id.as_str(), root_id.as_str()), ("c1", "r1"));
    let draft = draft.unwrap();
    assert_eq!(draft.message, "from the web app");
    assert_eq!(draft.file_ids, ["f1"]);
}

/// A stored draft can carry a server time ahead of this computer's clock;
/// what is typed here afterwards still wins, and is marked as this app's own.
#[tokio::test(flavor = "multi_thread")]
async fn typing_wins_over_a_draft_from_a_faster_clock() {
    let server = server_with_config(json!({"AllowSyncedDrafts": "true"})).await;
    on(&server, "GET", format!("users/{ME}/teams/t1/drafts"))
        .answer(json!([{
            "user_id": ME, "channel_id": "c1", "root_id": "",
            "message": "from the web app",
            "create_at": 1, "update_at": 9_000_000_000_000_i64
        }]))
        .await;
    let (sync, changes) = connected(&server).await;
    // The first save may come before the server's copy, the second after.
    sync.send(save_draft());
    tokio::time::sleep(Duration::from_millis(300)).await;
    sync.send(save_draft());
    let mut last = None;
    for _ in 0..2 {
        last = Some(
            next(&changes, |c| {
                matches!(
                    c,
                    ChangeSet::Draft {
                        saved_here: true,
                        ..
                    }
                )
            })
            .await,
        );
    }
    let Some(ChangeSet::Draft { draft, .. }) = last else {
        unreachable!()
    };
    assert_eq!(draft.unwrap().message, "half a thought");
}

/// A draft with files survives a relaunch: the next run publishes it from
/// the store before the server answers, so the composer gets it back.
#[tokio::test(flavor = "multi_thread")]
async fn a_saved_draft_and_its_files_come_back_after_a_relaunch() {
    let dir = tempfile::tempdir().unwrap();
    let on_disk = dir.path().join("account.sqlite");
    let server = server_with_config(json!({"AllowSyncedDrafts": "false"})).await;
    let connect = |sync: &matty_sync::SyncHandle| {
        sync.send(connect(&server));
    };
    {
        let sync = matty_sync::spawn(matty_store::Store::open(&on_disk).unwrap()).unwrap();
        let changes = sync.subscribe();
        connect(&sync);
        sync.send(Command::SaveDraft {
            channel_id: "c1".into(),
            root_id: String::new(),
            message: "half a thought".into(),
            file_ids: vec!["f1".into()],
        });
        next(&changes, |c| matches!(c, ChangeSet::Draft { .. })).await;
        drop(sync);
        tokio::time::sleep(Duration::from_millis(300)).await;
    }
    let sync = matty_sync::spawn(matty_store::Store::open(&on_disk).unwrap()).unwrap();
    let changes = sync.subscribe();
    connect(&sync);
    let draft = wait_for!(changes, ChangeSet::Draft { draft, .. } => draft);
    let draft = draft.unwrap();
    assert_eq!(draft.message, "half a thought");
    assert_eq!(draft.file_ids, ["f1"]);

    // Sending clears it: an empty draft deletes it, here and on relaunch.
    sync.send(Command::SaveDraft {
        channel_id: "c1".into(),
        root_id: String::new(),
        message: String::new(),
        file_ids: Vec::new(),
    });
    let ChangeSet::Draft { draft, .. } = next(&changes, |c| {
        matches!(c, ChangeSet::Draft { draft: None, .. })
    })
    .await
    else {
        unreachable!()
    };
    assert!(draft.is_none());
}

/// A Professional license, laid over the unlicensed fixture.
async fn licensed(server: &wiremock::MockServer) {
    on(&server, "GET", "license/client")
        .instead(json!({
            "IsLicensed": "true", "SkuShortName": "professional"
        }))
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_messages_are_not_listed_when_the_server_has_them_off() {
    // Licensed but off, and on but unlicensed: neither lists them.
    for (config, license) in [("false", true), ("true", false)] {
        let server = server_with_config(json!({"ScheduledPosts": config})).await;
        if license {
            licensed(&server).await;
        }
        let (_sync, _changes) = connected(&server).await;
        let paths = requested(&server).await;
        assert!(
            !paths.iter().any(|p| p.contains("scheduled")),
            "called {paths:?}"
        );
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn scheduled_messages_load_on_connect_when_the_server_has_them() {
    let server = server_with_config(json!({"ScheduledPosts": "true"})).await;
    licensed(&server).await;
    on(&server, "GET", "posts/scheduled/team/t1")
        .once(json!({
            "t1": [{"id": "s1", "channel_id": "c1", "message": "later",
                    "scheduled_at": 1_800_000_000_000_i64}],
            "directChannels": []
        }))
        .await;
    let (_sync, changes) = spawned(&server);
    let posts = wait_for!(changes, ChangeSet::Scheduled(posts) => posts);
    assert_eq!(posts[0].message, "later");
}
