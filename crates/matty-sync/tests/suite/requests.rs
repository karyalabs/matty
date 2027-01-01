//! What a request says when part of it fails: a change the server made is
//! never reported as refused, and a question that failed for a moment is
//! asked again.

use crate::common::{ME, connected, made, next, ok, on, refused, request, sent, server, wait_for};
use matty_sync::{ChangeSet, CommandError, GroupChange, IntegrationChange, Request};
use serde_json::json;
use wiremock::matchers::{body_json, body_partial_json};
use wiremock::{MockServer, ResponseTemplate};

fn busy() -> ResponseTemplate {
    refused(503, "app.busy", "Busy.")
}

/// Fails the first `GET route`, ahead of the mocks after it.
async fn busy_once(server: &MockServer, route: &str) {
    request("GET", route)
        .respond_with(busy())
        .up_to_n_times(1)
        .mount(server)
        .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn a_new_token_shows_its_secret_when_the_lists_do_not_load() {
    let server = server().await;
    on(&server, "POST", format!("users/{ME}/tokens"))
        .once(ok(
            json!({"id": "k1", "token": "mine", "description": "ci", "is_active": true}),
        ))
        .await;
    on(&server, "GET", format!("users/{ME}/tokens"))
        .answer(busy())
        .await;
    on(&server, "POST", "users/bot/tokens")
        .once(ok(
            json!({"id": "k2", "token": "bots", "description": "ci", "is_active": true}),
        ))
        .await;
    for list in [
        "hooks/incoming",
        "commands",
        "hooks/outgoing",
        "bots",
        "oauth/apps",
    ] {
        on(&server, "GET", list).answer(busy()).await;
    }
    on(&server, "GET", "oauth/outgoing_connections")
        .answer(busy())
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Request::CreateAccessToken {
        description: "ci".into(),
        expires_at: 0,
    });
    let (created, tokens) = wait_for!(
        changes, ChangeSet::AccessTokens { created, tokens } => (created.unwrap(), tokens)
    );
    assert_eq!(created.token, "mine");
    let listed: Vec<_> = tokens
        .iter()
        .map(|t| (t.id.as_str(), t.token.as_str()))
        .collect();
    assert_eq!(listed, [("k1", "")]);

    sync.send(Request::ChangeIntegration(
        7,
        IntegrationChange::BotToken {
            team_id: "t1".into(),
            user_id: "bot".into(),
            description: "ci".into(),
            expires_at: 0,
        },
    ));
    let all = wait_for!(changes, ChangeSet::Integrations(all) => all);
    assert_eq!((all.number, all.secret.as_deref()), (7, Some("bots")));
    assert!(all.failed.is_some());
}

/// A list the server would not give is empty; one that did not load says so.
#[tokio::test(flavor = "multi_thread")]
async fn integrations_say_when_a_list_did_not_load() {
    let server = server().await;
    for (list, status) in [("hooks/outgoing", 501), ("oauth/apps", 403)] {
        on(&server, "GET", list)
            .answer(refused(status, "api.off", "Off."))
            .await;
    }
    for list in ["hooks/incoming", "bots", "oauth/outgoing_connections"] {
        on(&server, "GET", list).answer(json!([])).await;
    }
    request("GET", "commands")
        .respond_with(busy())
        .up_to_n_times(1)
        .mount(&server)
        .await;
    on(&server, "GET", "commands")
        .answer(json!([{"id": "k1", "trigger": "deploy"}]))
        .await;
    let (sync, changes) = connected(&server).await;
    let list = || Request::Integrations {
        team_id: "t1".into(),
    };
    sync.send(list());
    let all = wait_for!(changes, ChangeSet::Integrations(all) => all);
    assert!(all.failed.is_some() && all.commands.is_empty());
    sync.send(list());
    let all = wait_for!(changes, ChangeSet::Integrations(all) => all);
    assert!(all.failed.is_none() && all.commands.len() == 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn changes_the_server_made_are_not_called_failed() {
    let server = server().await;
    on(&server, "PUT", format!("users/{ME}/mfa"))
        .once(json!({"status": "OK"}))
        .await;
    on(&server, "DELETE", "channels/c1/members/ada")
        .once(json!({"status": "OK"}))
        .await;
    on(&server, "POST", "groups")
        .once(made(json!({"id": "g1", "name": "crew"})))
        .await;
    on(&server, "GET", "groups").answer(busy()).await;
    on(&server, "GET", "groups/g1/members")
        .answer(json!({"members": [{"id": "ada", "username": "ada"}], "total_member_count": 1}))
        .await;
    let (sync, changes) = connected(&server).await;
    on(&server, "GET", "channels/c1/stats")
        .instead(busy())
        .await;
    request("GET", "users/me")
        .respond_with(busy())
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&server)
        .await;
    on(&server, "GET", "users/me")
        .instead(json!({"id": ME, "username": "me", "mfa_active": true}))
        .await;

    sync.send(Request::RemoveMember {
        channel_id: "c1".into(),
        user_id: "ada".into(),
    });
    sync.send(Request::ChangeGroup(GroupChange::Create {
        name: "crew".into(),
        display_name: "Crew".into(),
        user_ids: vec!["ada".into()],
    }));
    sync.send(Request::SetMfa {
        activate: true,
        code: "123456".into(),
    });
    let (mut group, mut mfa) = (false, false);
    while !(group && mfa) {
        match next(&changes, |_| true).await {
            ChangeSet::Failed(error) => panic!("{error:?}"),
            ChangeSet::GroupMembers { total, .. } => group = total == 1,
            ChangeSet::Mfa(on) => mfa = on,
            _ => {}
        }
    }
}

/// Each change is made; what it reloads is refused, or fails for a moment.
#[tokio::test(flavor = "multi_thread")]
async fn a_reload_that_failed_is_not_the_changes_failure() {
    let server = server().await;
    let done = || json!({"status": "OK"});
    for (verb, route) in [
        ("PUT", "channels/c1/members/ada/schemeRoles".to_owned()),
        ("PUT", "teams/t1/members/ada/roles".into()),
        ("DELETE", "teams/t1/members/ada".into()),
        ("DELETE", "teams/t1/image".into()),
        ("DELETE", format!("users/{ME}/image")),
        ("POST", format!("users/{ME}/sessions/revoke")),
        ("POST", "users/tokens/revoke".into()),
    ] {
        on(&server, verb, route).once(done()).await;
    }
    let (sync, changes) = connected(&server).await;
    for route in ["users", "teams/t1"] {
        on(&server, "GET", route)
            .instead(refused(403, "api.no", "No."))
            .await;
    }
    for route in ["users/me".to_owned(), format!("users/{ME}/sessions")] {
        on(&server, "GET", route)
            .instead(refused(403, "api.no", "No."))
            .await;
    }
    busy_once(&server, &format!("users/{ME}/tokens")).await;
    on(&server, "GET", format!("users/{ME}/tokens"))
        .answer(json!([]))
        .await;
    sync.send(Request::SetChannelAdmin {
        channel_id: "c1".into(),
        user_id: "ada".into(),
        admin: true,
    });
    sync.send(Request::TeamAdmin {
        team_id: "t1".into(),
        user_id: "ada".into(),
        admin: true,
    });
    sync.send(Request::RemoveFromTeam {
        team_id: "t1".into(),
        user_id: "ada".into(),
    });
    sync.send(Request::SetTeamIcon {
        team_id: "t1".into(),
        icon: None,
    });
    sync.send(Request::SetPicture { picture: None });
    sync.send(Request::RevokeSession {
        session_id: "s1".into(),
    });
    sync.send(Request::RevokeAccessToken {
        token_id: "k1".into(),
    });
    // The token's list is asked again a second later, after the rest.
    loop {
        match next(&changes, |_| true).await {
            ChangeSet::Failed(error) => panic!("{error:?}"),
            ChangeSet::AccessTokens { .. } => break,
            _ => {}
        }
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn one_refused_person_does_not_keep_the_others_out() {
    let server = server().await;
    let members = "channels/c1/members";
    on(&server, "POST", members)
        .and(body_json(json!({"user_id": "ada"})))
        .answer(refused(403, "api.no", "No."))
        .await;
    on(&server, "POST", members)
        .and(body_partial_json(json!({"user_id": "grace"})))
        .answer(made(json!({"channel_id": "c1", "user_id": "grace"})))
        .await;
    on(&server, "GET", "channels/c1/stats")
        .instead(json!({"channel_id": "c1", "member_count": 9}))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Request::AddMembers {
        channel_id: "c1".into(),
        user_ids: vec!["ada".into(), "grace".into()],
    });
    let (action, left_out) = wait_for!(
        changes, ChangeSet::Failed(CommandError::Server { action, target, .. })
            => (action, target)
    );
    assert_eq!((action, left_out.as_str()), ("add members", "ada"));
    let asked = sent(&server, "POST", "/channels/c1/members").await;
    assert_eq!(
        asked,
        [json!({"user_id": "ada"}), json!({"user_id": "grace"})]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn a_question_that_failed_for_a_moment_is_asked_again() {
    let server = server().await;
    busy_once(&server, "content_flagging/team/t1/status").await;
    on(&server, "GET", "content_flagging/team/t1/status")
        .once(json!({"enabled": true}))
        .await;
    on(&server, "GET", "content_flagging/flag/config")
        .answer(json!({"reasons": ["Spam"]}))
        .await;
    // Not licensed: that is an answer.
    on(&server, "GET", "content_flagging/team/t2/status")
        .once(refused(501, "api.license", "Not licensed."))
        .await;
    busy_once(&server, "custom_profile_attributes/fields").await;
    on(&server, "GET", "custom_profile_attributes/fields")
        .answer(json!([{"id": "f1", "name": "Department", "type": "text"}]))
        .await;
    on(&server, "GET", "users/ada/custom_profile_attributes")
        .answer(json!({"f1": "Engines"}))
        .await;
    request("POST", "opengraph")
        .respond_with(busy())
        .up_to_n_times(1)
        .mount(&server)
        .await;
    on(&server, "POST", "opengraph")
        .answer(json!({"url": "https://example.com", "title": "Example"}))
        .await;
    let (sync, changes) = connected(&server).await;
    for team_id in ["t1", "t2"] {
        sync.send(Request::ContentFlagging {
            team_id: team_id.into(),
        });
    }
    sync.send(Request::ProfileAttributes {
        user_id: "ada".into(),
    });
    sync.send(matty_sync::Command::LoadLinkPreview {
        url: "https://example.com".into(),
    });
    let mut left = 4;
    while left > 0 {
        match next(&changes, |_| true).await {
            ChangeSet::ContentFlagging { team_id, config } => {
                assert_eq!(config.is_some(), team_id == "t1", "{team_id}");
                left -= 1;
            }
            ChangeSet::ProfileAttributes { attributes, .. } => {
                assert_eq!(attributes[0].value, "Engines");
                left -= 1;
            }
            ChangeSet::LinkPreview { graph, .. } => {
                assert_eq!(graph.unwrap().title, "Example");
                left -= 1;
            }
            _ => {}
        }
    }
}

/// Jump to date lands on the day's first message in the channel, though
/// the day began with a reply in an older thread.
#[tokio::test(flavor = "multi_thread")]
async fn a_date_jump_passes_over_a_reply_that_came_first() {
    let server = server().await;
    on(&server, "POST", "teams/t1/posts/search")
        .answer(json!({"order": ["later", "first", "reply"], "posts": {
            "later": {"id": "later", "channel_id": "c1", "create_at": 130},
            "first": {"id": "first", "channel_id": "c1", "create_at": 120},
            "reply": {"id": "reply", "channel_id": "c1", "create_at": 110, "root_id": "old"}
        }}))
        .await;
    on(&server, "GET", "channels/c1/posts?before=reply")
        .answer(json!({"order": ["old"], "posts": {
            "old": {"id": "old", "channel_id": "c1", "create_at": 50}
        }}))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Request::JumpToDate {
        team_id: "t1".into(),
        channel_id: "c1".into(),
        days: vec![("2026-12-10".into(), 100)],
        time_zone_offset: 0,
        collapsed_threads: true,
    });
    let post = wait_for!(changes, ChangeSet::DateJump { post_id, .. } => post_id);
    assert_eq!(post.as_deref(), Some("first"));
}

/// A channel of this many messages, listed newest first by page: `m0` is
/// the oldest.
struct Long(u32);

impl wiremock::Respond for Long {
    fn respond(&self, request: &wiremock::Request) -> ResponseTemplate {
        let number = |key: &str| {
            let mut pairs = request.url.query_pairs();
            pairs
                .find(|(k, _)| k == key)
                .map_or(0, |(_, v)| v.parse().unwrap())
        };
        let (page, size): (u32, u32) = (number("page"), number("per_page"));
        let newest = self.0.saturating_sub(page * size);
        let ids: Vec<u32> = (newest.saturating_sub(size)..newest).rev().collect();
        let posts: serde_json::Map<_, _> = (ids.iter())
            .map(|i| {
                let id = format!("m{i}");
                (
                    id.clone(),
                    json!({"id": id, "channel_id": "c1", "create_at": 1 + i}),
                )
            })
            .collect();
        let order: Vec<String> = ids.iter().map(|i| format!("m{i}")).collect();
        ok(json!({"order": order, "posts": posts}))
    }
}

/// Going to a channel's first message finds it wherever the history ends,
/// and downloads two full pages of it at most.
#[tokio::test(flavor = "multi_thread")]
async fn the_first_message_is_found_without_reading_the_history() {
    for count in [1, 199, 200, 201, 400, 401, 1_600, 1_601, 123_456] {
        let server = server().await;
        let (sync, changes) = connected(&server).await;
        request("GET", "channels/c1/posts")
            .respond_with(Long(count))
            .with_priority(1)
            .mount(&server)
            .await;
        let before = server.received_requests().await.unwrap().len();
        sync.send(Request::JumpToDate {
            team_id: "t1".into(),
            channel_id: "c1".into(),
            days: Vec::new(),
            time_zone_offset: 0,
            collapsed_threads: false,
        });
        let post = wait_for!(changes, ChangeSet::DateJump { post_id, .. } => post_id);
        assert_eq!(post.as_deref(), Some("m0"), "of {count}");
        let requests = server.received_requests().await.unwrap();
        let full = (requests[before..].iter())
            .filter(|r| r.url.query().is_some_and(|q| q.contains("per_page=200")))
            .count();
        assert!(full <= 2, "{full} full pages for {count}");
    }
}
