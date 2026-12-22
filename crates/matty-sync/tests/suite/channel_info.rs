//! An open channel's header and counts reach the app.
#![allow(clippy::unwrap_used)]

use crate::common::{next, ok, on, opened, server, spawned};
use matty_sync::{ChangeSet, Command, Request};
use serde_json::json;
use wiremock::ResponseTemplate;

#[tokio::test(flavor = "multi_thread")]
async fn an_open_channel_sends_itself_and_its_counts() {
    let server = server().await;
    on("GET", "/api/v4/channels/c1/stats")
        .respond_with(ok(json!({
            "channel_id": "c1", "member_count": 12, "guest_count": 0,
            "pinnedpost_count": 3, "files_count": 0
        })))
        .expect(1)
        .mount(&server)
        .await;

    let (_sync, changes) = opened(&server);
    // The counts and the channel load side by side, so either may come
    // first.
    let (mut header, mut counts) = (None, None);
    while header.is_none() || counts.is_none() {
        match next(&changes, |c| {
            matches!(c, ChangeSet::Channel { .. } | ChangeSet::Stats(_))
        })
        .await
        {
            ChangeSet::Channel { channel, member } => header = Some((channel, member)),
            ChangeSet::Stats(stats) => counts = Some(stats),
            _ => unreachable!(),
        }
    }
    let (channel, member) = header.unwrap();
    assert_eq!(channel.display_name, "C1");
    assert_eq!(member.unwrap().notify_props["mark_unread"], "all");
    let stats = counts.unwrap();
    assert_eq!((stats.member_count, stats.pinnedpost_count), (12, 3));
}

#[tokio::test(flavor = "multi_thread")]
async fn channel_settings_reach_the_server_and_come_back() {
    use crate::common::ME;
    use wiremock::matchers::body_json;
    let server = server().await;
    on("GET", "/api/v4/channels/c1/stats")
        .respond_with(ok(json!({
            "channel_id": "c1", "member_count": 3, "pinnedpost_count": 0
        })))
        .mount(&server)
        .await;
    on("PUT", "/api/v4/channels/c1/patch")
        .and(body_json(json!({"header": "Ship it"})))
        .respond_with(ok(json!({
            "id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1",
            "header": "Ship it", "update_at": 5
        })))
        .expect(1)
        .mount(&server)
        .await;
    on(
        "PUT",
        format!("/api/v4/channels/c1/members/{ME}/notify_props"),
    )
    .and(body_json(json!({"desktop": "mention"})))
    .respond_with(ok(json!({"status": "OK"})))
    .expect(1)
    .mount(&server)
    .await;
    on("GET", format!("/api/v4/channels/c1/members/{ME}"))
        .respond_with(ok(json!({
            "channel_id": "c1", "user_id": ME,
            "notify_props": {"mark_unread": "all", "desktop": "mention"}
        })))
        .mount(&server)
        .await;
    // Opening a channel the cache doesn't have fetches it (#965), at any
    // point, so the channel as fetched differs from the patch's answer.
    on("GET", "/api/v4/channels/c1")
        .respond_with(ok(json!({
            "id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1",
            "header": "", "update_at": 1
        })))
        .mount(&server)
        .await;
    on("POST", "/api/v4/channels/c1/members")
        .and(body_json(json!({"user_id": "ada"})))
        .respond_with(ResponseTemplate::new(201).set_body_json(json!({
            "channel_id": "c1", "user_id": "ada"
        })))
        .expect(1)
        .mount(&server)
        .await;

    let (sync, changes) = opened(&server);
    next(&changes, |c| matches!(c, ChangeSet::Stats(_))).await;

    sync.send(Request::PatchChannel {
        channel_id: "c1".into(),
        patch: matty_api::ChannelPatch {
            header: Some("Ship it".into()),
            ..Default::default()
        },
    });
    next(
        &changes,
        |c| matches!(c, ChangeSet::Channel { channel, .. } if channel.header == "Ship it"),
    )
    .await;

    sync.send(Request::SetChannelNotifications {
        channel_id: "c1".into(),
        props: std::collections::HashMap::from([("desktop".into(), "mention".into())]),
    });
    next(&changes, |c| {
        matches!(c, ChangeSet::Channel { member: Some(m), .. }
            if m.notify_props.get("desktop").map(String::as_str) == Some("mention"))
    })
    .await;

    sync.send(Request::AddMembers {
        channel_id: "c1".into(),
        user_ids: vec!["ada".into()],
    });
    next(&changes, |c| matches!(c, ChangeSet::Stats(_))).await;
}

/// The app forgets a channel's counts when the user moves on, so opening
/// it again asks the server again rather than showing no members.
#[tokio::test(flavor = "multi_thread")]
async fn a_reopened_channel_sends_its_counts_again() {
    let server = server().await;
    on("GET", "/api/v4/channels/c1/stats")
        .respond_with(ok(json!({
            "channel_id": "c1", "member_count": 12, "pinnedpost_count": 3
        })))
        .expect(2)
        .mount(&server)
        .await;

    let (sync, changes) = spawned(&server);
    let open = || Command::OpenChannel {
        channel_id: "c1".into(),
    };
    sync.send(open());
    next(&changes, |c| matches!(c, ChangeSet::Stats(_))).await;
    sync.send(Command::CloseChannel {
        channel_id: "c1".into(),
    });
    sync.send(open());
    let again = next(&changes, |c| matches!(c, ChangeSet::Stats(_))).await;
    let ChangeSet::Stats(stats) = again else {
        unreachable!()
    };
    assert_eq!(stats.member_count, 12);
}
