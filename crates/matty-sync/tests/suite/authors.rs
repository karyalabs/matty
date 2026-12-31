//! The people behind the posts on screen reach the app (#98).

use crate::common::{ME, on, opened, server, wait_for};
use matty_sync::{ChangeSet, Command};
use serde_json::json;
use wiremock::matchers::body_json;

#[tokio::test(flavor = "multi_thread")]
async fn an_unknown_author_is_fetched_once_and_sent() {
    let server = server().await;
    on(&server, "GET", format!("users/{ME}/channels/c1/posts/unread")).instead(json!({
            "order": ["p1", "p2"],
            "posts": {
                "p1": {"id": "p1", "channel_id": "c1", "user_id": "ada", "create_at": 1, "update_at": 1, "message": "one"},
                "p2": {"id": "p2", "channel_id": "c1", "user_id": "ada", "create_at": 2, "update_at": 2, "message": "two"}
            }
        })).await;
    on(&server, "POST", "users/ids")
        .once(json!([
            {"id": "ada", "username": "ada", "first_name": "Ada", "last_name": "Lovelace"}
        ]))
        .await;

    let (sync, changes) = opened(&server);
    let users = wait_for!(changes, ChangeSet::Users(users) => users);
    assert_eq!(users.len(), 1);
    assert_eq!(users[0].first_name, "Ada");

    // Known now: the next window of the same posts asks for no one, and a
    // second subscriber gets Ada from the cache.
    let again = sync.subscribe();
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    let users = wait_for!(again, ChangeSet::Users(users) => users);
    assert_eq!(users[0].id, "ada");
}

#[tokio::test(flavor = "multi_thread")]
async fn everyone_who_reacted_is_fetched_for_the_tooltip() {
    let server = server().await;
    on(&server, "GET", format!("users/{ME}/channels/c1/posts/unread")).instead(json!({
            "order": ["p1"],
            "posts": {
                "p1": {"id": "p1", "channel_id": "c1", "user_id": "ada", "create_at": 1, "update_at": 1, "message": "ship it",
                    "metadata": {"reactions": [
                        {"user_id": "bo", "post_id": "p1", "emoji_name": "rocket", "create_at": 2},
                        {"user_id": "cy", "post_id": "p1", "emoji_name": "rocket", "create_at": 3}
                    ]}}
            }
        })).await;
    on(&server, "POST", "users/ids")
        .and(body_json(json!(["ada", "bo", "cy"])))
        .once(json!([
            {"id": "ada", "username": "ada"},
            {"id": "bo", "username": "bo"},
            {"id": "cy", "username": "cy"}
        ]))
        .await;

    let (_sync, changes) = opened(&server);
    let users = wait_for!(changes, ChangeSet::Users(users) => users);
    let mut ids: Vec<_> = users.iter().map(|user| user.id.as_str()).collect();
    ids.sort_unstable();
    assert_eq!(ids, ["ada", "bo", "cy"]);
}

/// A failed lookup is made again the next time the person's posts show.
#[tokio::test(flavor = "multi_thread")]
async fn an_author_whose_lookup_failed_is_asked_for_again() {
    let server = server().await;
    on(&server, "GET", format!("users/{ME}/channels/c1/posts/unread"))
        .instead(json!({
            "order": ["p1"],
            "posts": {
                "p1": {"id": "p1", "channel_id": "c1", "user_id": "ada", "create_at": 1, "update_at": 1, "message": "one"}
            }
        }))
        .await;
    crate::common::request("POST", "users/ids")
        .respond_with(wiremock::ResponseTemplate::new(500))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    on(&server, "POST", "users/ids")
        .answer(json!([{"id": "ada", "username": "ada", "first_name": "Ada"}]))
        .await;
    let (sync, changes) = opened(&server);
    let asked = async || crate::common::asked(&server, "/users/ids").await;
    assert!(crate::common::until(asked).await);
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    sync.send(Command::OpenChannel {
        channel_id: "c1".into(),
    });
    let users = wait_for!(changes, ChangeSet::Users(users) => users);
    assert_eq!(users[0].first_name, "Ada");
}
