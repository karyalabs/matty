//! Links in messages find their channel or person from the cache, else the
//! server (#85, #103).

use crate::common::{
    connected, get, on, refused, requested, server, server_slow_channels, spawned, wait_for,
};
use matty_sync::{ChangeSet, Command, LinkAnswer, LinkQuery};
use serde_json::json;

async fn resolve(
    sync: &matty_sync::SyncHandle,
    changes: &async_channel::Receiver<ChangeSet>,
    query: LinkQuery,
) -> Option<LinkAnswer> {
    sync.send(Command::ResolveLink {
        query: query.clone(),
    });
    wait_for!(
        changes, ChangeSet::LinkResolved { answer, query: asked, .. }
            if asked == query => answer
    )
}

#[tokio::test(flavor = "multi_thread")]
async fn a_cached_channel_answers_without_the_server() {
    let server = server().await;
    let (sync, changes) = connected(&server).await;
    let answer = resolve(
        &sync,
        &changes,
        LinkQuery::Channel {
            team_id: "t1".into(),
            name: "c1".into(),
        },
    )
    .await;
    assert!(matches!(answer, Some(LinkAnswer::Channel(channel)) if channel.id == "c1"));
}

/// At a launch with no cache, as in a browser, the app asks about the
/// channel its address names as soon as it knows the teams. The server
/// would name the channel without saying the user is in it, and the app
/// would offer to join it (#2691).
#[tokio::test(flavor = "multi_thread")]
async fn a_link_waits_for_the_channels_still_loading() {
    let server = server_slow_channels(std::time::Duration::from_millis(800)).await;
    let (sync, changes) = spawned(&server);
    // The teams are known, their channels not yet.
    wait_for!(changes, ChangeSet::Unreads { teams } if !teams.is_empty());
    let answer = resolve(
        &sync,
        &changes,
        LinkQuery::Channel {
            team_id: "t1".into(),
            name: "c1".into(),
        },
    )
    .await;
    assert!(matches!(answer, Some(LinkAnswer::Channel(channel)) if channel.id == "c1"));
    let asked = requested(&server).await;
    assert!(
        !asked.iter().any(|path| path.contains("/channels/name/")),
        "answered from the channels that came: {asked:?}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_permalink_finds_its_channel_on_the_server() {
    let server = server().await;
    get(
        "posts/p9",
        json!({"id": "p9", "channel_id": "c9", "user_id": "u2", "root_id": "p1", "message": "hi"}),
    )
    .mount(&server)
    .await;
    get(
        "channels/c9",
        json!({"id": "c9", "team_id": "t1", "type": "O", "name": "elsewhere", "display_name": "Elsewhere"}),
    )
    .mount(&server)
    .await;
    on(&server, "GET", "posts/gone")
        .answer(refused(404, "app.post.get.app_error", "not found"))
        .await;
    let (sync, changes) = connected(&server).await;
    let found = resolve(
        &sync,
        &changes,
        LinkQuery::Post {
            post_id: "p9".into(),
        },
    )
    .await;
    assert!(matches!(
        found,
        Some(LinkAnswer::Post { channel, root_id })
            if channel.name == "elsewhere" && root_id == "p1"
    ));
    let gone = resolve(
        &sync,
        &changes,
        LinkQuery::Post {
            post_id: "gone".into(),
        },
    )
    .await;
    assert_eq!(gone, None);
}

#[tokio::test(flavor = "multi_thread")]
async fn a_username_is_asked_about() {
    let server = server().await;
    on(&server, "POST", "users/usernames")
        .answer(json!([{"id": "u7", "username": "ana"}]))
        .await;
    let (sync, changes) = connected(&server).await;
    let answer = resolve(
        &sync,
        &changes,
        LinkQuery::User {
            username: "ana".into(),
        },
    )
    .await;
    assert!(matches!(answer, Some(LinkAnswer::User(user)) if user.id == "u7"));
}
