//! The channel the app will open is fetched with the account, not after
//! the sidebar: what the web's first screen waits on with nothing cached.

use crate::common::{ME, asked, ok, on, request, server, spawned, until, wait_for};
use matty_sync::{ChangeSet, Command};
use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn a_prefetched_channel_and_its_authors_load_before_it_opens_and_once() {
    let server = server().await;
    request("GET", format!("users/{ME}/channels/c1/posts/unread")).respond_with(ok(json!({
            "order": ["p1", "p2"],
            "posts": {
                "p1": {"id": "p1", "channel_id": "c1", "user_id": "ada", "create_at": 1, "update_at": 1, "message": "one"},
                "p2": {"id": "p2", "channel_id": "c1", "user_id": "ada", "create_at": 2, "update_at": 2, "message": "two"}
            }
        }))).with_priority(1).expect(1).mount(&server).await;
    on(&server, "POST", "users/ids")
        .once(json!([
            {"id": "ada", "username": "ada", "first_name": "Ada"}
        ]))
        .await;

    // The channel's counts come with it; the second ask, when it opens,
    // answers too late to be what the header first shows.
    request("GET", "channels/c1/stats")
        .respond_with(ok(
            json!({"channel_id": "c1", "member_count": 7, "pinnedpost_count": 0}),
        ))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    request("GET", "channels/c1/stats")
        .respond_with(
            ok(json!({"channel_id": "c1", "member_count": 7, "pinnedpost_count": 0}))
                .set_delay(std::time::Duration::from_secs(30)),
        )
        .with_priority(2)
        .mount(&server)
        .await;

    let (sync, changes) = spawned(&server);
    sync.send(Command::Prefetch {
        channel_id: "c1".into(),
    });
    // The author arrives with nothing open.
    let users = wait_for!(changes, ChangeSet::Users(users) => users);
    assert_eq!(users[0].first_name, "Ada");

    // Its counts were asked for too, before it opens.
    assert!(
        until(async || asked(&server, "/channels/c1/stats").await).await,
        "the prefetch did not ask for the channel's counts"
    );

    // Opening it shows the posts from the cache, with no second fetch, and
    // the counts at once.
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    let stats = wait_for!(changes, ChangeSet::Stats(stats) => stats);
    assert_eq!(stats.member_count, 7);
    let channel_id = wait_for!(
        changes, ChangeSet::Posts { channel_id, posts, .. }
            if posts.len() == 2 => channel_id
    );
    assert_eq!(channel_id, "c1");
}
