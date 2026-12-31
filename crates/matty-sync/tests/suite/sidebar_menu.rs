//! The sidebar's row menu: closing a conversation reaches the server as a
//! preference, and favorites move the channel between its categories
//! (PLAN §4.1).

use crate::common::{
    self, ME, connected, made, next, on, saved_preferences, sent, server, until, wait_for,
};
use matty_api::models::{Post, Preference};
use matty_api::ws::{Posted, WsEvent};
use matty_model::sidebar::SidebarSection;
use matty_sync::{ChangeSet, Command, CommandError, Request};
use serde_json::{Value, json};
use wiremock::MockServer;

#[tokio::test(flavor = "multi_thread")]
async fn closing_a_conversation_hides_it_and_tells_the_server() {
    let server = server().await;
    let dm = format!("{ME}__ada");
    on(&server, "GET", "users/me/teams/t1/channels")
        .instead(json!([
            {"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1"},
            {"id": "d1", "team_id": "", "type": "D", "name": dm, "display_name": ""}
        ]))
        .await;
    on(
        &server,
        "GET",
        format!("users/{ME}/teams/t1/channels/members"),
    )
    .instead(json!([
        {"channel_id": "c1", "user_id": ME, "notify_props": {}},
        {"channel_id": "d1", "user_id": ME, "notify_props": {}}
    ]))
    .await;
    on(&server, "GET", "users/me/teams/t1/channels/categories").instead(json!({
            "categories": [
                {"id": "cat", "team_id": "t1", "type": "channels", "display_name": "Channels", "channel_ids": ["c1"]},
                {"id": "dms", "team_id": "t1", "type": "direct_messages", "display_name": "Direct Messages", "channel_ids": ["d1"]}
            ],
            "order": ["cat", "dms"]
        })).await;
    on(&server, "POST", "users/ids")
        .answer(json!([{"id": "ada", "username": "ada"}]))
        .await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(json!({"status": "OK"}))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::CloseDirect {
        channel_id: "d1".into(),
    });
    let sections = wait_for!(
        changes, ChangeSet::Sidebar { sections, .. }
            if sections.iter().any(|s| s.kind == "direct_messages") => sections
    );
    let dms = sections
        .iter()
        .find(|s| s.kind == "direct_messages")
        .unwrap();
    assert!(dms.channels.is_empty(), "{:?}", dms.channels);

    until(async || saved_preferences(&server).await.len() == 1).await;
    let saved = saved_preferences(&server).await;
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0]["category"], "direct_channel_show");
    assert_eq!(saved[0]["name"], "ada");
    assert_eq!(saved[0]["value"], "false");

    // A new message brings it back, unread.
    let listed = |sections: &[SidebarSection]| -> Vec<i64> {
        let channels = sections.iter().flat_map(|section| &section.channels);
        channels
            .filter(|channel| channel.id == "d1")
            .map(|channel| channel.unreads.messages)
            .collect()
    };
    let message = |id: &str| {
        Command::Event(Box::new(WsEvent::Posted(Box::new(Posted {
            post: Post {
                id: id.into(),
                channel_id: "d1".into(),
                user_id: "ada".into(),
                ..Post::default()
            },
            channel_type: "D".into(),
            ..Posted::default()
        }))))
    };
    sync.send(message("p1"));
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if listed(&sections) == [1]);

    // Opening it shows it for good, as in the web app, not only until read.
    sync.send(Command::OpenChannel {
        channel_id: "d1".into(),
    });
    sync.send(Command::ViewChannel {
        channel_id: "d1".into(),
        prev_channel_id: String::new(),
    });
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if listed(&sections) == [0]);
    until(async || saved_preferences(&server).await.len() == 2).await;
    let shown = &saved_preferences(&server).await[1];
    assert_eq!(
        (&shown["category"], &shown["name"], &shown["value"]),
        (&json!("direct_channel_show"), &json!("ada"), &json!("true"))
    );

    // It closes while on screen and with a message unread too.
    sync.send(message("p2"));
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if listed(&sections) == [1]);
    sync.send(Command::CloseDirect {
        channel_id: "d1".into(),
    });
    wait_for!(changes, ChangeSet::Sidebar { sections, .. } if listed(&sections).is_empty());
}

/// The server moves a favorite to its category and says so only with the
/// preference: the event for the categories is empty.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_favorite_moves_to_the_favorites() {
    let server = server().await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(json!({"status": "OK"}))
        .await;
    let (sync, changes) = connected(&server).await;
    until(async || {
        let requests = server.received_requests().await.unwrap_or_default();
        requests
            .iter()
            .any(|r| r.url.path().ends_with("/channels/categories"))
    })
    .await;
    on(&server, "GET", "users/me/teams/t1/channels/categories")
        .instead(json!({
            "categories": [
                {"id": "fav", "team_id": "t1", "type": "favorites", "display_name": "Favorites", "channel_ids": ["c1"]},
                {"id": "cat", "team_id": "t1", "type": "channels", "display_name": "Channels", "channel_ids": []}
            ],
            "order": ["fav", "cat"]
        }))
        .await;

    sync.send(Command::SetFavorite {
        channel_id: "c1".into(),
        favorite: true,
    });
    sync.send(Command::Event(Box::new(WsEvent::SidebarCategoryUpdated(
        Vec::new(),
    ))));
    sync.send(Command::Event(Box::new(WsEvent::PreferencesChanged(vec![
        Preference {
            user_id: ME.into(),
            category: "favorite_channel".into(),
            name: "c1".into(),
            value: "true".into(),
        },
    ]))));
    let sections = wait_for!(
        changes, ChangeSet::Sidebar { sections, .. }
            if sections.iter().any(|s| s.kind == "favorites") => sections
    );
    assert_eq!(sections[0].channels[0].id, "c1");
}

/// The server, with the team's categories replaced by `categories` in
/// `order`, taking category writes.
async fn server_with(categories: Value, order: Value) -> MockServer {
    let server = server().await;
    on(&server, "GET", "users/me/teams/t1/channels/categories")
        .instead(json!({"categories": categories, "order": order}))
        .await;
    on(&server, "PUT", "users/me/teams/t1/channels/categories")
        .answer(json!([]))
        .await;
    server
}

/// A category of the team, named by its id.
fn category(id: &str, kind: &str, channel_ids: Value) -> Value {
    json!({"id": id, "team_id": "t1", "type": kind, "display_name": id, "channel_ids": channel_ids})
}

/// The categories the PUT requests in `sent` carry, as (id, channel ids).
fn updated(sent: &[(String, String, Value)]) -> Vec<(String, Value)> {
    sent.iter()
        .filter(|(method, _, _)| method == "PUT")
        .flat_map(|(_, _, body)| {
            body.as_array()
                .map(|categories| categories.to_vec())
                .unwrap_or_default()
                .into_iter()
                .map(|category| {
                    (
                        category["id"].as_str().unwrap_or_default().to_owned(),
                        category["channel_ids"].clone(),
                    )
                })
                .collect::<Vec<_>>()
        })
        .collect()
}

/// Favorites with `c2`, an empty Channels and a folder with `c1`, with the
/// folder first.
fn folder_fixture() -> (Value, Value) {
    (
        json!([
            category("fav", "favorites", json!(["c2"])),
            category("cat", "channels", json!([])),
            category("mine", "custom", json!(["c1"]))
        ]),
        json!(["fav", "mine", "cat"]),
    )
}

/// Favoriting moves the channel, as the web app does: first in Favorites
/// and out of the folder it was in. A `favorite_channel` preference only
/// makes the server add it to Favorites beside the folder (#2463).
#[tokio::test(flavor = "multi_thread")]
async fn favoriting_a_channel_in_a_folder_takes_it_out_of_the_folder() {
    let (categories, order) = folder_fixture();
    let server = server_with(categories, order).await;
    let (sync, _changes) = connected(&server).await;

    sync.send(Command::SetFavorite {
        channel_id: "c1".into(),
        favorite: true,
    });
    let updated = updated(&category_requests(&server, 2).await);
    assert_eq!(updated.len(), 2, "{updated:?}");
    assert!(
        updated.contains(&("fav".into(), json!(["c1", "c2"]))),
        "{updated:?}"
    );
    assert!(updated.contains(&("mine".into(), json!([]))), "{updated:?}");
    // A preference is not what moves it.
    assert!(sent(&server, "PUT", "preferences").await.is_empty());
}

/// A channel of Favorites did not decode. With nothing cached the rest shows,
/// but is not written back: the server would lose the odd one.
#[tokio::test(flavor = "multi_thread")]
async fn categories_that_are_not_whole_are_not_sent_back() {
    let categories = json!([
        category("fav", "favorites", json!(["c2", {"id": "c3"}])),
        category("cat", "channels", json!(["c1"]))
    ]);
    let server = server_with(categories, json!(["fav", "cat"])).await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::SetFavorite {
        channel_id: "c1".into(),
        favorite: true,
    });
    wait_for!(
        changes,
        ChangeSet::Failed(CommandError::Server {
            action: "change category",
            ..
        })
    );
    assert!(sent(&server, "PUT", "categories").await.is_empty());
}

/// A channel already first in Favorites and nowhere else is left alone:
/// nothing is written.
#[tokio::test(flavor = "multi_thread")]
async fn favoriting_a_favorite_writes_nothing() {
    let server = server_with(
        json!([category("fav", "favorites", json!(["c1"]))]),
        json!(["fav"]),
    )
    .await;
    let (sync, _changes) = connected(&server).await;

    sync.send(Command::SetFavorite {
        channel_id: "c1".into(),
        favorite: true,
    });
    tokio::time::sleep(std::time::Duration::from_millis(400)).await;
    let sent = category_requests(&server, 0).await;
    assert!(sent.is_empty(), "{sent:?}");
}

/// Out of Favorites the channel goes to the end of the category its kind
/// lives in, and Favorites is written without it.
#[tokio::test(flavor = "multi_thread")]
async fn unfavoriting_a_channel_puts_it_back_at_the_end_of_its_category() {
    let server = server_with(
        json!([
            category("fav", "favorites", json!(["c1"])),
            category("cat", "channels", json!(["c2"]))
        ]),
        json!(["fav", "cat"]),
    )
    .await;
    let (sync, _changes) = connected(&server).await;

    sync.send(Command::SetFavorite {
        channel_id: "c1".into(),
        favorite: false,
    });
    let updated = updated(&category_requests(&server, 2).await);
    assert_eq!(updated.len(), 2, "{updated:?}");
    assert!(updated.contains(&("fav".into(), json!([]))), "{updated:?}");
    assert!(
        updated.contains(&("cat".into(), json!(["c2", "c1"]))),
        "{updated:?}"
    );
}

/// A channel a folder holds as well, as favoriting used to leave it
/// (#2463), leaves Favorites and stays in the folder: it is not put in
/// Channels too, and the folder is not written. The folder comes first,
/// so the first category holding it is not the one it leaves.
#[tokio::test(flavor = "multi_thread")]
async fn unfavoriting_a_channel_a_folder_holds_too_leaves_it_in_the_folder() {
    let server = server_with(
        json!([
            category("mine", "custom", json!(["c1"])),
            category("fav", "favorites", json!(["c1"])),
            category("cat", "channels", json!(["c2"]))
        ]),
        json!(["mine", "fav", "cat"]),
    )
    .await;
    let (sync, _changes) = connected(&server).await;

    sync.send(Command::SetFavorite {
        channel_id: "c1".into(),
        favorite: false,
    });
    let sent = category_requests(&server, 1).await;
    let updated = updated(&sent);
    assert_eq!(updated, vec![("fav".into(), json!([]))], "{sent:?}");
}

/// A direct message has no team of its own: its team is the one of the
/// category that holds it, and out of Favorites it goes back to Direct
/// messages.
#[tokio::test(flavor = "multi_thread")]
async fn a_direct_message_is_favorited_in_the_team_of_its_category() {
    let server = server_with(
        json!([
            category("fav", "favorites", json!([])),
            category("cat", "channels", json!(["c1"])),
            category("dms", "direct_messages", json!(["d1"]))
        ]),
        json!(["fav", "cat", "dms"]),
    )
    .await;
    // The message's other user, whom the sidebar looks up at load.
    on(&server, "POST", "users/ids")
        .answer(json!([{"id": "ada", "username": "ada"}]))
        .await;
    let dm = format!("{ME}__ada");
    on(&server, "GET", "users/me/teams/t1/channels")
        .instead(json!([
            {"id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1"},
            {"id": "d1", "team_id": "", "type": "D", "name": dm, "display_name": ""}
        ]))
        .await;
    on(
        &server,
        "GET",
        format!("users/{ME}/teams/t1/channels/members"),
    )
    .instead(json!([
        {"channel_id": "c1", "user_id": ME, "notify_props": {}},
        {"channel_id": "d1", "user_id": ME, "notify_props": {}}
    ]))
    .await;
    let (sync, _changes) = connected(&server).await;

    sync.send(Command::SetFavorite {
        channel_id: "d1".into(),
        favorite: true,
    });
    let updated = updated(&category_requests(&server, 2).await);
    assert_eq!(updated.len(), 2, "{updated:?}");
    assert!(
        updated.contains(&("fav".into(), json!(["d1"]))),
        "{updated:?}"
    );
    assert!(updated.contains(&("dms".into(), json!([]))), "{updated:?}");
}
#[tokio::test(flavor = "multi_thread")]
async fn choosing_collapsed_threads_tells_the_server_and_the_window() {
    let server = common::server_with_config(json!({"CollapsedThreads": "default_off"})).await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(json!({"status": "OK"}))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Command::SetCollapsedThreads { on: true });
    next(&changes, |c| matches!(c, ChangeSet::CollapsedThreads(true))).await;
    until(async || !saved_preferences(&server).await.is_empty()).await;
    let saved = saved_preferences(&server).await;
    assert_eq!(saved.len(), 1, "{saved:?}");
    assert_eq!(saved[0]["category"], "display_settings");
    assert_eq!(saved[0]["name"], "collapsed_reply_threads");
    assert_eq!(saved[0]["value"], "on");
}

/// A channel read before collapsed reply threads went off has none of its
/// replies here, so it is read again when it opens next.
#[tokio::test(flavor = "multi_thread")]
async fn a_channel_seen_with_collapsed_threads_gets_its_replies_without_them() {
    let server = common::server_with_config(json!({"CollapsedThreads": "default_on"})).await;
    on(&server, "PUT", format!("users/{ME}/preferences"))
        .answer(json!({"status": "OK"}))
        .await;
    let (sync, changes) = connected(&server).await;
    let reads = async || common::times_asked(&server, "/channels/c1/posts/unread").await;
    let open = || {
        sync.send(Command::OpenChannel {
            channel_id: "c1".into(),
        });
    };
    let close = || {
        sync.send(Command::CloseChannel {
            channel_id: "c1".into(),
        });
    };
    open();
    assert!(until(async || reads().await > 0).await);
    let before = reads().await;
    close();
    sync.send(Command::SetCollapsedThreads { on: false });
    next(&changes, |c| {
        matches!(c, ChangeSet::CollapsedThreads(false))
    })
    .await;
    assert_eq!(reads().await, before);
    open();
    assert!(until(async || reads().await > before).await);
}

/// The categories requests the server received, as (method, path, body),
/// once there are `count`.
async fn category_requests(server: &MockServer, count: usize) -> Vec<(String, String, Value)> {
    let received = async || {
        let mut requests = server.received_requests().await.unwrap_or_default();
        requests.retain(|r| {
            r.method.as_str() != "GET" && r.url.path().contains("/channels/categories")
        });
        requests
    };
    until(async || received().await.len() >= count).await;
    received()
        .await
        .iter()
        .map(|r| {
            let body = serde_json::from_slice(&r.body).unwrap_or(Value::Null);
            (r.method.to_string(), r.url.path().to_owned(), body)
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn categories_are_created_renamed_moved_into_and_deleted_on_the_server() {
    let server = server().await;
    on(&server, "GET", "users/me/teams/t1/channels/categories").instead(json!({
            "categories": [
                {"id": "cat", "team_id": "t1", "type": "channels", "display_name": "Channels", "channel_ids": ["c1"]},
                {"id": "mine", "team_id": "t1", "type": "custom", "display_name": "Mine", "channel_ids": ["c2"]}
            ],
            "order": ["mine", "cat"]
        })).await;
    on(&server, "POST", "users/me/teams/t1/channels/categories")
        .answer(made(json!({"id": "new"})))
        .await;
    on(&server, "PUT", "users/me/teams/t1/channels/categories")
        .answer(json!([]))
        .await;
    on(
        &server,
        "DELETE",
        "users/me/teams/t1/channels/categories/mine",
    )
    .answer(json!({}))
    .await;
    // Loaded: the categories are stored.
    let (sync, _changes) = connected(&server).await;

    sync.send(Command::CreateCategory {
        team_id: "t1".into(),
        name: "Projects".into(),
        channel_id: Some("c1".into()),
    });
    sync.send(Command::RenameCategory {
        category_id: "mine".into(),
        name: "Ours".into(),
    });
    sync.send(Command::MoveToCategory {
        channel_ids: vec!["c1".into()],
        category_id: "mine".into(),
    });
    sync.send(Command::DeleteCategory {
        category_id: "mine".into(),
    });
    let sent = category_requests(&server, 5).await;
    // Moving c1 also writes Channels, the category it leaves, without it.
    assert_eq!(sent.len(), 5, "{sent:?}");
    let find = |verb: &'static str| sent.iter().filter(move |(m, _, _)| m == verb);
    let created = &find("POST").next().unwrap().2;
    assert_eq!(created["display_name"], "Projects");
    assert_eq!(created["type"], "custom");
    assert_eq!(created["user_id"], ME);
    assert_eq!(created["channel_ids"], json!(["c1"]));
    let updates: Vec<&Value> = find("PUT").map(|(_, _, body)| &body[0]).collect();
    assert!(
        updates
            .iter()
            .any(|c| c["display_name"] == "Ours" && c["user_id"] == ME),
        "{updates:?}"
    );
    assert!(
        updates
            .iter()
            .any(|c| c["channel_ids"] == json!(["c1", "c2"])),
        "{updates:?}"
    );
    assert!(
        updates
            .iter()
            .any(|c| c["id"] == "cat" && c["channel_ids"] == json!([])),
        "{updates:?}"
    );
    assert_eq!(
        find("DELETE").next().unwrap().1,
        "/api/v4/users/me/teams/t1/channels/categories/mine"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn archiving_and_making_private_reach_the_server() {
    let server = server().await;
    on(&server, "DELETE", "channels/c1")
        .answer(json!({"status": "OK"}))
        .await;
    on(&server, "PUT", "channels/c2/privacy")
        .answer(
            json!({"id": "c2", "team_id": "t1", "type": "P", "name": "c2", "display_name": "C2"}),
        )
        .await;
    let (sync, _changes) = connected(&server).await;

    sync.send(Request::SetChannelPrivacy {
        channel_id: "c2".into(),
        private: true,
    });
    sync.send(Request::ArchiveChannel {
        channel_id: "c1".into(),
    });
    let archived = async || sent(&server, "DELETE", "/channels/c1").await.len() == 1;
    let private = async || sent(&server, "PUT", "/channels/c2/privacy").await;
    assert!(until(async || archived().await && !private().await.is_empty()).await);
    assert_eq!(private().await[0], json!({"privacy": "P"}));
}

#[tokio::test(flavor = "multi_thread")]
async fn removing_a_member_reaches_the_server_and_recounts() {
    let server = server().await;
    on(&server, "DELETE", "channels/c1/members/ada")
        .answer(json!({"status": "OK"}))
        .await;
    on(&server, "GET", "channels/c1/stats")
        .instead(json!({"channel_id": "c1", "member_count": 4}))
        .await;
    let (sync, changes) = connected(&server).await;

    // The open channel's own stats fetch may still be on its way; only
    // stats asked for after the removal count.
    let removal = |requests: &[wiremock::Request]| {
        requests.iter().position(|r| {
            r.method.as_str() == "DELETE" && r.url.path() == "/api/v4/channels/c1/members/ada"
        })
    };
    sync.send(Request::RemoveMember {
        channel_id: "c1".into(),
        user_id: "ada".into(),
    });
    wait_for!(changes, ChangeSet::Stats(stats) if stats.member_count == 4);
    let recounted = until(async || {
        let requests = server.received_requests().await.unwrap_or_default();
        let after = removal(&requests).map_or(&[][..], |at| &requests[at..]);
        after.iter().any(|r| r.url.path().ends_with("/c1/stats"))
    });
    assert!(recounted.await, "no removal followed by a recount");
}

#[tokio::test(flavor = "multi_thread")]
async fn editing_the_profile_patches_only_the_changed_fields() {
    let server = server().await;
    on(&server, "PUT", format!("users/{ME}/patch"))
        .answer(json!({"id": ME, "username": "me", "first_name": "Ada", "position": "Engineer"}))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Request::UpdateProfile {
        patch: matty_api::ProfilePatch {
            first_name: Some("Ada".into()),
            position: Some("Engineer".into()),
            ..Default::default()
        },
    });
    wait_for!(
        changes, ChangeSet::Users(users)
            if users.iter().any(|u| u.id == ME && u.position == "Engineer")
    );
    assert_eq!(
        sent(&server, "PUT", "/patch").await[0],
        json!({"first_name": "Ada", "position": "Engineer"})
    );
}

/// `server` had an image called `file`, then its removal.
async fn uploaded_then_reset(server: &MockServer, file: &str) {
    let requests = server.received_requests().await.unwrap_or_default();
    let image = |verb: &str| {
        requests
            .iter()
            .find(|r| r.method.as_str() == verb && r.url.path().ends_with("/image"))
    };
    let upload = image("POST").unwrap_or_else(|| panic!("{file} was not uploaded"));
    let body = String::from_utf8_lossy(&upload.body);
    assert!(body.contains("name=\"image\""), "{body}");
    assert!(body.contains(&format!("filename=\"{file}\"")), "{body}");
    assert!(image("DELETE").is_some(), "{file} was not removed");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_picture_uploads_and_a_removed_one_resets() {
    let server = server().await;
    for verb in ["POST", "DELETE"] {
        on(&server, verb, format!("users/{ME}/image"))
            .answer(json!({"status": "OK"}))
            .await;
    }
    on(&server, "GET", "users/me")
        .instead(json!({"id": ME, "username": "me", "last_picture_update": 42}))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Request::SetPicture {
        picture: Some((b"\x89PNG fake".to_vec(), "me.png".into())),
    });
    wait_for!(
        changes, ChangeSet::Users(users)
            if users.iter().any(|u| u.id == ME && u.last_picture_update == 42)
    );
    sync.send(Request::SetPicture { picture: None });
    next(&changes, |c| matches!(c, ChangeSet::Users(_))).await;

    uploaded_then_reset(&server, "me.png").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_team_icon_uploads_and_a_removed_one_goes() {
    let server = server().await;
    for verb in ["POST", "DELETE"] {
        on(&server, verb, "teams/t1/image")
            .answer(json!({"status": "OK"}))
            .await;
    }
    on(&server, "GET", "teams/t1")
        .instead(
            json!({"id": "t1", "name": "t1", "display_name": "Team", "last_team_icon_update": 42}),
        )
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Request::SetTeamIcon {
        team_id: "t1".into(),
        icon: Some((b"\x89PNG fake".to_vec(), "team.png".into())),
    });
    wait_for!(
        changes, ChangeSet::TeamSettings(team)
            if team.id == "t1" && team.last_team_icon_update == 42
    );
    sync.send(Request::SetTeamIcon {
        team_id: "t1".into(),
        icon: None,
    });
    next(&changes, |c| matches!(c, ChangeSet::TeamSettings(_))).await;

    uploaded_then_reset(&server, "team.png").await;
}

#[tokio::test(flavor = "multi_thread")]
async fn deactivating_the_account_tells_the_server() {
    let server = server().await;
    on(&server, "PUT", format!("users/{ME}/active"))
        .answer(json!({"status": "OK"}))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Request::DeactivateAccount);
    next(&changes, |c| matches!(c, ChangeSet::Deactivated)).await;

    let bodies = sent(&server, "PUT", "/active").await;
    assert_eq!(
        bodies,
        [json!({"active": false})],
        "the account was deactivated"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn categories_and_channels_move_up_and_down() {
    let server = server().await;
    on(&server, "GET", "users/me/teams/t1/channels/categories").instead(json!({
            "categories": [
                {"id": "cat", "team_id": "t1", "type": "channels", "display_name": "Channels",
                 "sorting": "alpha", "channel_ids": ["c1", "c2", "c3"]},
                {"id": "mine", "team_id": "t1", "type": "custom", "display_name": "Mine", "channel_ids": []}
            ],
            "order": ["cat", "mine"]
        })).await;
    on(&server, "PUT", "users/me/teams/t1/channels/categories")
        .answer(json!([]))
        .await;
    on(
        &server,
        "PUT",
        "users/me/teams/t1/channels/categories/order",
    )
    .answer(json!(["mine", "cat"]))
    .await;
    let (sync, _changes) = connected(&server).await;

    // Already at the top: nothing is sent.
    sync.send(Command::MoveCategory {
        category_id: "cat".into(),
        up: true,
    });
    sync.send(Command::MoveCategory {
        category_id: "mine".into(),
        up: true,
    });
    sync.send(Command::MoveChannel {
        category_id: "cat".into(),
        channel_id: "c3".into(),
        up: true,
    });
    let sent = category_requests(&server, 2).await;
    assert_eq!(sent.len(), 2, "{sent:?}");
    let order = sent.iter().find(|(_, p, _)| p.ends_with("/order")).unwrap();
    assert_eq!(order.2, json!(["mine", "cat"]));
    let moved = sent.iter().find(|(_, p, _)| !p.ends_with("/order"));
    let moved = &moved.unwrap().2[0];
    assert_eq!(moved["channel_ids"], json!(["c1", "c3", "c2"]));
    assert_eq!(moved["sorting"], "manual");
}

#[tokio::test(flavor = "multi_thread")]
async fn dragged_channels_and_categories_land_where_they_are_dropped() {
    let server = server().await;
    on(&server, "GET", "users/me/teams/t1/channels/categories")
        .instead(json!({
            "categories": [
                {"id": "cat", "team_id": "t1", "type": "custom", "display_name": "Folder",
                 "sorting": "alpha", "channel_ids": ["c1", "c2", "c3"]},
                {"id": "fav", "team_id": "t1", "type": "favorites", "display_name": "Favorites",
                 "channel_ids": ["c4", "c5"]},
                {"id": "dms", "team_id": "t1", "type": "direct_messages", "display_name": "DMs",
                 "channel_ids": []}
            ],
            "order": ["cat", "fav", "dms"]
        }))
        .await;
    on(&server, "PUT", "users/me/teams/t1/channels/categories")
        .answer(json!([]))
        .await;
    on(
        &server,
        "PUT",
        "users/me/teams/t1/channels/categories/order",
    )
    .answer(json!(["dms", "cat", "fav"]))
    .await;
    let (sync, _changes) = connected(&server).await;

    // Already in place: nothing is sent.
    sync.send(Command::PlaceChannel {
        source_id: "cat".into(),
        channel_id: "c1".into(),
        category_id: "cat".into(),
        index: 0,
    });
    // Into another category, between its rows.
    sync.send(Command::PlaceChannel {
        source_id: "cat".into(),
        channel_id: "c2".into(),
        category_id: "fav".into(),
        index: 1,
    });
    // A category to the top.
    sync.send(Command::PlaceCategory {
        category_id: "dms".into(),
        index: 0,
    });
    let sent = category_requests(&server, 3).await;
    assert_eq!(sent.len(), 3, "{sent:?}");
    let order = sent.iter().find(|(_, p, _)| p.ends_with("/order")).unwrap();
    assert_eq!(order.2, json!(["dms", "cat", "fav"]));
    let category = |id: &str| {
        &sent
            .iter()
            .find(|(_, _, body)| body[0]["id"] == id)
            .unwrap()
            .2[0]
    };
    let moved = category("fav");
    assert_eq!(moved["channel_ids"], json!(["c4", "c2", "c5"]));
    assert_eq!(moved["sorting"], "manual");
    let folder = category("cat");
    assert_eq!(folder["channel_ids"], json!(["c1", "c3"]));
    assert_eq!(folder["sorting"], "alpha");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_custom_status_is_set_then_cleared_and_the_user_reloads() {
    let server = server().await;
    for verb in ["PUT", "DELETE"] {
        on(&server, verb, format!("users/{ME}/status/custom"))
            .answer(json!({"status": "OK"}))
            .await;
    }
    on(&server, "GET", "users/me")
        .instead(json!({
            "id": ME, "username": "me",
            "props": {"customStatus": "{\"emoji\":\"calendar\",\"text\":\"In a meeting\"}"}
        }))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Request::SetCustomStatus {
        status: Some(matty_api::models::CustomStatus {
            emoji: "calendar".into(),
            text: "In a meeting".into(),
            duration: String::new(),
            expires_at: String::new(),
        }),
    });
    next(&changes, |c| {
        matches!(c, ChangeSet::Users(users)
            if users.iter().any(|u| u.id == ME
                && u.custom_status().is_some_and(|s| s.text == "In a meeting")))
    })
    .await;
    sync.send(Request::SetCustomStatus { status: None });
    let requests = async |verb| sent(&server, verb, "/status/custom").await;
    let cleared = until(async || !requests("DELETE").await.is_empty()).await;
    assert!(cleared, "the status was never cleared");
    let status = &requests("PUT").await[0];
    assert_eq!(status["emoji"], "calendar");
    // The server refuses an end that is not a time, so none is sent.
    assert_eq!(status["duration"], "");
    assert!(status.get("expires_at").is_none(), "{status}");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_category_sorts_as_its_sort_menu_picks() {
    let server = server().await;
    on(&server, "GET", "users/me/teams/t1/channels/categories")
        .instead(json!({
            "categories": [
                {"id": "dms", "team_id": "t1", "type": "direct_messages", "display_name": "DMs",
                 "sorting": "recent", "channel_ids": ["d1", "d2"]}
            ],
            "order": ["dms"]
        }))
        .await;
    on(&server, "PUT", "users/me/teams/t1/channels/categories")
        .answer(json!([]))
        .await;
    let (sync, _changes) = connected(&server).await;

    // Already sorted that way: nothing is sent.
    sync.send(Command::SortCategory {
        category_id: "dms".into(),
        sorting: "recent".into(),
    });
    sync.send(Command::SortCategory {
        category_id: "dms".into(),
        sorting: "alpha".into(),
    });
    let sent = category_requests(&server, 1).await;
    assert_eq!(sent.len(), 1, "{sent:?}");
    let sorted = &sent[0].2[0];
    assert_eq!(sorted["id"], "dms");
    assert_eq!(sorted["sorting"], "alpha");
    assert_eq!(sorted["channel_ids"], json!(["d1", "d2"]));
}

#[tokio::test(flavor = "multi_thread")]
async fn a_category_is_closed_and_opened_on_the_server_too() {
    let server = server().await;
    // It gives back what was saved last.
    let saved = std::sync::Arc::new(std::sync::Mutex::new(json!([
        {"id": "dms", "team_id": "t1", "type": "direct_messages", "display_name": "DMs",
         "sorting": "recent", "channel_ids": ["d1", "d2"]}
    ])));
    let kept = saved.clone();
    on(&server, "GET", "users/me/teams/t1/channels/categories")
        .instead(move |_: &wiremock::Request| {
            let categories = kept.lock().unwrap().clone();
            common::ok(json!({"categories": categories, "order": ["dms"]}))
        })
        .await;
    on(&server, "PUT", "users/me/teams/t1/channels/categories")
        .instead(move |request: &wiremock::Request| {
            *saved.lock().unwrap() = serde_json::from_slice(&request.body).unwrap();
            common::ok(json!([]))
        })
        .await;
    let (sync, _changes) = connected(&server).await;

    for collapsed in [true, false] {
        sync.send(Command::CollapseCategory {
            category_id: "dms".into(),
            collapsed,
        });
    }
    let sent = category_requests(&server, 2).await;
    let closed: Vec<_> = sent.iter().map(|put| &put.2[0]["collapsed"]).collect();
    assert_eq!(closed, [&json!(true), &json!(false)]);
    assert_eq!(sent[0].2[0]["channel_ids"], json!(["d1", "d2"]));
}
