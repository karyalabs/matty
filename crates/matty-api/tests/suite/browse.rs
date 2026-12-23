//! M1 feature endpoints (#17): search, saved and pinned posts, browsing and
//! joining channels, direct and group messages, reactions and autocomplete.
//! Responses were recorded from the seeded Mattermost 10.5 dev server.

use crate::common::{fixture, made, ok, on, recorded, request};
use matty_api::{
    Client, SearchQuery,
    models::{Channel, ChannelMember, PostList, Reaction, SearchResults, UserAutocomplete},
};
use serde_json::{Value, json};
use wiremock::MockServer;
use wiremock::matchers::{body_json, query_param_is_missing};

#[test]
fn post_lists_decode() {
    let found: SearchResults = fixture("search_posts");
    let hits: Vec<_> = found.list.ordered().collect();
    assert_eq!(hits.len(), 1);
    assert!(hits[0].message.contains("zebrafish"));
    // The database backend does not report matches; the server sends null.
    assert!(found.matches.is_empty());
    let with_matches: SearchResults = serde_json::from_value(json!({
        "order": [], "posts": {}, "matches": { "p1": ["zebrafish"] }
    }))
    .unwrap();
    assert_eq!(with_matches.matches["p1"], ["zebrafish"]);

    let saved: PostList = fixture("saved_posts");
    assert!(!saved.order.is_empty());
    assert_eq!(saved.ordered().count(), saved.order.len());

    let pinned: PostList = fixture("pinned_posts");
    assert!(!pinned.order.is_empty());
    assert!(pinned.ordered().all(|p| p.is_pinned));
}

#[test]
fn reactions_decode() {
    let reactions: Vec<Reaction> = fixture("reactions");
    assert_eq!(reactions.len(), 2);
    assert!(reactions.iter().any(|r| r.emoji_name == "+1"));
    let post = reactions[0].post_id.clone();
    assert!(
        reactions
            .iter()
            .all(|r| r.post_id == post && r.create_at > 0)
    );
}

#[test]
fn channels_decode() {
    let public: Vec<Channel> = fixture("public_channels");
    assert!(public.iter().all(|c| c.kind == "O"));
    assert!(public.iter().any(|c| c.name == "busy"));

    let searched: Vec<Channel> = fixture("search_channels");
    assert!(searched.iter().any(|c| c.name == "design"));
    let completed: Vec<Channel> = fixture("autocomplete_channels");
    assert!(completed.iter().any(|c| c.name == "engineering"));

    let joined: ChannelMember = fixture("channel_member_added");
    assert!(!joined.channel_id.is_empty() && !joined.user_id.is_empty());
    assert!(joined.roles.contains("channel_user"));

    let direct: Channel = fixture("direct_channel");
    assert_eq!(direct.kind, "D");
    assert!(direct.team_id.is_empty());
    assert!(direct.name.contains("__"));
    let group: Channel = fixture("group_channel");
    assert_eq!(group.kind, "G");
    assert!(group.display_name.contains(','));
}

#[test]
fn user_autocomplete_decodes() {
    let in_team: UserAutocomplete = fixture("users_autocomplete");
    assert!(!in_team.users.is_empty());
    assert!(in_team.out_of_channel.is_empty());
    let in_channel: UserAutocomplete = fixture("users_autocomplete_in_channel");
    assert!(!in_channel.users.is_empty());
    let split: UserAutocomplete = serde_json::from_value(json!({
        "users": [{ "id": "u1", "username": "ada" }],
        "out_of_channel": [{ "id": "u2", "username": "alan" }]
    }))
    .unwrap();
    assert_eq!(split.out_of_channel[0].username, "alan");
}

#[tokio::test]
async fn search_sends_every_field() {
    let server = MockServer::start().await;
    on(&server, "POST", "teams/t1/posts/search")
        .and(body_json(json!({
            "terms": "from:ada release",
            "is_or_search": true,
            "time_zone_offset": 19800,
            "page": 2,
            "per_page": 50,
            "include_deleted_channels": true
        })))
        .once(recorded("search_posts"))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let query = SearchQuery {
        is_or_search: true,
        time_zone_offset: 19800,
        page: 2,
        per_page: 50,
        include_deleted_channels: true,
        ..SearchQuery::new("from:ada release")
    };
    let found = client.search_posts("t1", &query).await.unwrap();
    assert_eq!(found.list.order.len(), 1);
    assert_eq!(
        serde_json::to_value(SearchQuery::new("x")).unwrap(),
        json!({
            "terms": "x", "is_or_search": false, "time_zone_offset": 0, "page": 0,
            "per_page": 20, "include_deleted_channels": false
        })
    );
}

#[tokio::test]
async fn requests_use_the_expected_paths_and_bodies() {
    let server = MockServer::start().await;
    let done = || ok(json!({ "status": "OK" }));
    let mocks = [
        request("GET", "users/me1/posts/flagged?page=1&per_page=30")
            .respond_with(ok(recorded("saved_posts"))),
        request("GET", "channels/c1/pinned").respond_with(ok(recorded("pinned_posts"))),
        request("POST", "posts/p1/pin").respond_with(done()),
        request("POST", "posts/p1/unpin").respond_with(done()),
        request("GET", "posts/p1/reactions").respond_with(ok(Value::Null)),
        request("GET", "teams/t1/channels?page=0&per_page=60")
            .respond_with(ok(recorded("public_channels"))),
        request("POST", "teams/t1/channels/search")
            .and(body_json(json!({ "term": "des" })))
            .respond_with(ok(recorded("search_channels"))),
        request("GET", "teams/t1/channels/autocomplete?name=eng")
            .respond_with(ok(fixture::<Value>("autocomplete_channels"))),
        request("POST", "channels/c1/members")
            .and(body_json(json!({ "user_id": "me1" })))
            .respond_with(made(recorded("channel_member_added"))),
        request("DELETE", "channels/c1/members/me1").respond_with(done()),
        request("POST", "channels/direct")
            .and(body_json(json!(["me1", "u2"])))
            .respond_with(made(recorded("direct_channel"))),
        request("POST", "channels/group")
            .and(body_json(json!(["me1", "u2", "u3"])))
            .respond_with(made(recorded("group_channel"))),
        request("GET", "users/autocomplete?name=ad&in_team=t1")
            .and(query_param_is_missing("in_channel"))
            .respond_with(ok(recorded("users_autocomplete"))),
    ];
    for mock in mocks {
        mock.expect(1).mount(&server).await;
    }
    let client = Client::new(server.uri()).unwrap().with_token("t");
    client.saved_posts("me1", 1, 30).await.unwrap();
    client.pinned_posts("c1").await.unwrap();
    client.pin_post("p1").await.unwrap();
    client.unpin_post("p1").await.unwrap();
    assert!(client.post_reactions("p1").await.unwrap().is_empty());
    client.public_channels("t1", 0, 60).await.unwrap();
    client.search_channels("t1", "des").await.unwrap();
    client.autocomplete_channels("t1", "eng").await.unwrap();
    client.add_channel_member("c1", "me1").await.unwrap();
    client.remove_channel_member("c1", "me1").await.unwrap();
    assert_eq!(client.direct_channel("me1", "u2").await.unwrap().kind, "D");
    let group = ["me1", "u2", "u3"].map(String::from);
    assert_eq!(client.group_channel(&group).await.unwrap().kind, "G");
    client
        .autocomplete_users("ad", Some("t1"), None)
        .await
        .unwrap();
}

#[tokio::test]
async fn browsing_creating_and_team_people_use_the_expected_requests() {
    let server = MockServer::start().await;
    on(&server, "POST", "channels/stats/member_count")
        .and(body_json(json!(["c1", "c2"])))
        .once(json!({"c1": 3, "c2": 12}))
        .await;
    on(&server, "POST", "channels")
        .and(body_json(json!({
            "team_id": "t1", "name": "ship-it", "display_name": "Ship it",
            "purpose": "", "type": "P"
        })))
        .once(made(json!({
            "id": "c9", "team_id": "t1", "type": "P", "name": "ship-it", "display_name": "Ship it"
        })))
        .await;
    on(
        &server,
        "GET",
        "users?in_team=t1&active=true&page=0&per_page=200",
    )
    .once(json!([{"id": "u2", "username": "ada"}]))
    .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let counts = client
        .channel_member_counts(&["c1".into(), "c2".into()])
        .await
        .unwrap();
    assert_eq!(counts["c2"], 12);
    let created = client
        .create_channel(&matty_api::NewChannel {
            team_id: "t1".into(),
            name: "ship-it".into(),
            display_name: "Ship it".into(),
            purpose: String::new(),
            kind: "P".into(),
        })
        .await
        .unwrap();
    assert_eq!(created.id, "c9");
    assert_eq!(
        client.team_users("t1", 0, 200).await.unwrap()[0].username,
        "ada"
    );
}

#[tokio::test]
async fn channel_settings_use_the_expected_requests() {
    let server = MockServer::start().await;
    on(&server, "PUT", "channels/c1/patch").and(body_json(json!({ "header": "Ship it" }))).once(json!({
            "id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1", "header": "Ship it"
        })).await;
    on(&server, "PUT", "channels/c1/members/me1/notify_props")
        .and(body_json(
            json!({ "mark_unread": "mention", "desktop": "all" }),
        ))
        .once(json!({ "status": "OK" }))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let patch = matty_api::ChannelPatch {
        header: Some("Ship it".into()),
        ..matty_api::ChannelPatch::default()
    };
    assert_eq!(
        client.patch_channel("c1", &patch).await.unwrap().header,
        "Ship it"
    );
    let props = std::collections::HashMap::from([
        ("mark_unread".to_string(), "mention".to_string()),
        ("desktop".to_string(), "all".to_string()),
    ]);
    client
        .update_channel_notify_props("c1", "me1", &props)
        .await
        .unwrap();
}

/// #208: a channel's members with their roles, and making one an admin.
#[tokio::test]
async fn channel_members_and_admins_use_the_expected_requests() {
    let server = MockServer::start().await;
    on(
        &server,
        "GET",
        "users?in_channel=c1&active=true&sort=admin&page=0&per_page=200",
    )
    .once(json!([{"id": "u2", "username": "ada"}]))
    .await;
    on(&server, "GET", "channels/c1/members?page=0&per_page=200")
        .once(json!([
            {"channel_id": "c1", "user_id": "u2", "roles": "channel_user", "scheme_admin": true}
        ]))
        .await;
    on(&server, "PUT", "channels/c1/members/u2/schemeRoles")
        .and(body_json(
            json!({ "scheme_admin": false, "scheme_user": true }),
        ))
        .once(json!({ "status": "OK" }))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    assert_eq!(
        client.channel_users("c1", 0, 200).await.unwrap()[0].username,
        "ada"
    );
    let members: Vec<ChannelMember> = client.channel_members("c1", 0, 200).await.unwrap();
    assert!(members[0].scheme_admin);
    client.set_channel_admin("c1", "u2", false).await.unwrap();
}

#[tokio::test]
async fn people_not_in_a_channel_are_asked_of_the_team() {
    let server = MockServer::start().await;
    on(
        &server,
        "GET",
        "users?in_team=t1&not_in_channel=c1&active=true&page=0&per_page=100",
    )
    .once(json!([{"id": "u3", "username": "bo"}]))
    .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let users = client
        .users_not_in_channel("t1", "c1", false, 0, 100)
        .await
        .unwrap();
    assert_eq!(users[0].username, "bo");
}

#[tokio::test]
async fn joining_and_leaving_teams_use_the_expected_requests() {
    let server = MockServer::start().await;
    let member = json!({"team_id": "t2", "user_id": "me1", "roles": "team_user"});
    let mocks = [
        request("GET", "teams?page=0&per_page=200").respond_with(ok(json!([{
            "id": "t2", "name": "design", "display_name": "Design", "type": "O",
            "description": "Pixels and type", "allow_open_invite": true
        }]))),
        request("POST", "teams/t2/members")
            .and(body_json(json!({ "team_id": "t2", "user_id": "me1" })))
            .respond_with(made(member.clone())),
        request("POST", "teams/members/invite?invite_id=inv1").respond_with(made(member)),
        request("DELETE", "teams/t2/members/me1").respond_with(ok(json!({"status": "OK"}))),
    ];
    for mock in mocks {
        mock.expect(1).mount(&server).await;
    }
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let teams = client.teams(0, 200).await.unwrap();
    assert_eq!(teams[0].description, "Pixels and type");
    assert!(teams[0].allow_open_invite);
    assert_eq!(
        client.add_team_member("t2", "me1").await.unwrap().team_id,
        "t2"
    );
    assert_eq!(
        client.join_team_by_invite("inv1").await.unwrap().team_id,
        "t2"
    );
    client.remove_team_member("t2", "me1").await.unwrap();
}

#[tokio::test]
async fn authorized_apps_list_and_deauthorize_at_the_server_root() {
    let server = MockServer::start().await;
    on(&server, "GET", "users/me1/oauth/apps/authorized")
        .once(json!([{"id": "app1", "name": "Standup Helper"}]))
        .await;
    // The web app posts here, outside API v4.
    on(&server, "POST", "/oauth/deauthorize")
        .and(body_json(json!({"client_id": "app1"})))
        .once(json!({"status": "OK"}))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let apps = client.authorized_oauth_apps("me1").await.unwrap();
    assert_eq!(apps[0].name, "Standup Helper");
    client.deauthorize_oauth_app("app1").await.unwrap();
}

#[tokio::test]
async fn group_synced_lists_ask_for_the_groups_people_only() {
    let server = MockServer::start().await;
    on(
        &server,
        "GET",
        "users?not_in_team=t1&group_constrained=true",
    )
    .once(json!([]))
    .await;
    on(
        &server,
        "GET",
        "users?not_in_channel=c1&group_constrained=true",
    )
    .once(json!([]))
    .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    client.users_not_in_team("t1", true, 0, 100).await.unwrap();
    client
        .users_not_in_channel("t1", "c1", true, 0, 100)
        .await
        .unwrap();
}

#[tokio::test]
async fn a_channel_banner_is_patched_whole() {
    let server = MockServer::start().await;
    on(&server, "PUT", "channels/c1/patch").and(body_json(json!({
            "banner_info": { "enabled": true, "text": "Release freeze", "background_color": "#d24b4e" }
        }))).once(json!({
            "id": "c1", "team_id": "t1", "type": "O", "name": "c1", "display_name": "C1",
            "banner_info": { "enabled": true, "text": "Release freeze", "background_color": "#d24b4e" }
        })).await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let banner = matty_api::models::ChannelBanner {
        enabled: true,
        text: "Release freeze".into(),
        background_color: "#d24b4e".into(),
    };
    let patch = matty_api::ChannelPatch {
        banner_info: Some(banner.clone()),
        ..matty_api::ChannelPatch::default()
    };
    assert_eq!(
        client
            .patch_channel("c1", &patch)
            .await
            .unwrap()
            .banner_info,
        Some(banner)
    );
}

#[tokio::test]
async fn a_guest_invite_carries_its_message() {
    let server = MockServer::start().await;
    on(
        &server,
        "POST",
        "teams/t1/invite-guests/email?graceful=true",
    )
    .and(body_json(json!({
        "emails": ["ada@example.com"],
        "channels": ["c1"],
        "message": "Welcome aboard"
    })))
    .once(json!([
        { "email": "ada@example.com", "error": null }
    ]))
    .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let outcomes = client
        .invite_guests_by_email(
            "t1",
            &["ada@example.com".to_string()],
            &["c1".to_string()],
            "Welcome aboard",
        )
        .await
        .unwrap();
    assert_eq!(outcomes.len(), 1);
    assert_eq!(outcomes[0].error, None);
}

#[tokio::test]
async fn invites_say_which_went_out() {
    let server = MockServer::start().await;
    on(&server, "POST", "teams/t1/invite/email?graceful=true")
        .and(body_json(json!(["ada@example.com", "sam@example.com"])))
        .once(json!([
            { "email": "ada@example.com", "error": null },
            { "email": "sam@example.com", "error": {
                "id": "api.team.invite_members.already.app_error",
                "message": "This person is already a team member."
            } }
        ]))
        .await;
    on(&server, "POST", "teams/t1/members/batch?graceful=true")
        .and(body_json(json!([{ "team_id": "t1", "user_id": "u1" }])))
        .once(json!([
            { "user_id": "u1", "member": { "team_id": "t1", "user_id": "u1" }, "error": null }
        ]))
        .await;
    let client = Client::new(server.uri()).unwrap().with_token("t");
    let outcomes = client
        .invite_by_email(
            "t1",
            &["ada@example.com".to_string(), "sam@example.com".to_string()],
        )
        .await
        .unwrap();
    assert_eq!(outcomes[0].error, None);
    assert_eq!(
        outcomes[1]
            .error
            .as_ref()
            .map(|error| error.message.as_str()),
        Some("This person is already a team member.")
    );
    let added = client
        .add_team_members("t1", &["u1".to_string()])
        .await
        .unwrap();
    assert_eq!(added[0].user_id, "u1");
    assert_eq!(added[0].error, None);
}
