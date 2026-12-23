//! Team switching (#89): sync keeps every team's sidebar and the rail's
//! badges, so the app can show any team at once, and the Threads list
//! follows the team on screen.

use crate::common::{
    self, ME, connected, made, next, ok, on, refused, request, server, spawned, wait_for,
};
use matty_sync::{ChangeSet, Command, Request};
use serde_json::json;

use wiremock::{Mock, MockServer};

fn get(route: &str, body: serde_json::Value) -> Mock {
    request("GET", route)
        .respond_with(ok(body))
        // Ahead of the one-team server's own answers.
        .with_priority(1)
}

/// The common server with a second team, t2, holding channel c2 with one
/// unread mention and an icon.
async fn two_teams() -> MockServer {
    let server = server().await;
    two_teams_on(&server).await;
    server
}

/// Puts the user in a second team, t2, on `server`.
async fn two_teams_on(server: &MockServer) {
    for mock in [
        get(
            "users/me/teams",
            json!([
                {"id": "t1", "name": "one", "display_name": "One", "type": "O"},
                {"id": "t2", "name": "two", "display_name": "Two", "type": "O",
                 "last_team_icon_update": 1700}
            ]),
        ),
        get(
            "users/me/teams/t2/channels",
            json!([{"id": "c2", "team_id": "t2", "type": "O", "name": "c2",
                    "display_name": "C2", "total_msg_count": 3, "total_msg_count_root": 3}]),
        ),
        get(
            &format!("users/{ME}/teams/t2/channels/members"),
            json!([{"channel_id": "c2", "user_id": ME, "msg_count": 0, "mention_count": 1,
                    "mention_count_root": 1, "notify_props": {"mark_unread": "all"}}]),
        ),
        get(
            "users/me/teams/t2/channels/categories",
            json!({"categories": [{"id": "cat2", "team_id": "t2", "type": "channels",
                    "display_name": "Channels", "channel_ids": ["c2"]}], "order": ["cat2"]}),
        ),
    ] {
        mock.mount(server).await;
    }
}

fn thread(id: &str, channel: &str) -> serde_json::Value {
    json!({"id": id, "reply_count": 1, "last_reply_at": 300, "last_viewed_at": 100,
           "participants": [], "unread_replies": 1, "unread_mentions": 0,
           "post": {"id": id, "channel_id": channel, "user_id": "ada", "root_id": "",
                    "create_at": 100, "update_at": 100, "message": id}})
}

#[tokio::test(flavor = "multi_thread")]
async fn every_teams_sidebar_and_badge_arrive_for_the_rail() {
    let server = two_teams().await;
    let (_sync, changes) = spawned(&server);
    // The other team's sidebar comes too, so switching paints from it.
    let sections = wait_for!(
        changes, ChangeSet::Sidebar { sections, team_id, .. }
            if team_id == "t2" && !sections.is_empty() => sections
    );
    assert_eq!(sections[0].channels[0].id, "c2");
    let teams = wait_for!(
        changes, ChangeSet::Unreads { teams }
            if teams.len() == 2 && teams.iter().any(|t| t.id == "t2" && t.mentions == 1) => teams
    );
    let t2 = teams.iter().find(|t| t.id == "t2").unwrap();
    assert!(t2.has_unreads, "{t2:?}");
    assert_eq!(t2.icon, 1700, "the rail shows the team's icon");
    let t1 = teams.iter().find(|t| t.id == "t1").unwrap();
    assert_eq!((t1.has_unreads, t1.mentions, t1.icon), (false, 0, 0));
}

#[tokio::test(flavor = "multi_thread")]
async fn the_threads_list_follows_the_team_on_screen() {
    let server = two_teams().await;
    for (team, root) in [("t1", "r1"), ("t2", "r2")] {
        on(&server, "GET", format!("users/{ME}/teams/{team}/threads"))
            .once(json!({
                "threads": [thread(root, if team == "t1" { "c1" } else { "c2" })],
                "total": 1,
            }))
            .await;
    }
    let (sync, changes) = connected(&server).await;

    sync.send(Command::OpenThreadList {
        team_id: "t1".into(),
    });
    wait_for!(
        changes, ChangeSet::ThreadList { team_id, threads, .. }
            if team_id == "t1" && threads.len() == 1
    );

    // The app switches to t2: t1's list stops following, t2's is read.
    sync.send(Command::CloseThreadList {
        team_id: "t1".into(),
    });
    sync.send(Command::OpenThreadList {
        team_id: "t2".into(),
    });
    let (threads, roots) = wait_for!(
        changes, ChangeSet::ThreadList { threads, roots, team_id, .. }
            if team_id == "t2" && threads.len() == 1 => (threads, roots)
    );
    assert_eq!(threads[0].id, "r2");
    assert_eq!(threads[0].channel_id, "c2");
    assert_eq!(roots[0].id, "r2");
    // Let the server calls land before the mocks check their counts.
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
}

#[tokio::test(flavor = "multi_thread")]
async fn joining_an_open_team_loads_it_and_leaving_drops_it() {
    let server = server().await;
    get(
        "teams",
        json!([
            {"id": "t1", "name": "one", "display_name": "One", "type": "O", "allow_open_invite": true},
            {"id": "t3", "name": "zebra", "display_name": "Zebra", "type": "O", "allow_open_invite": true},
            {"id": "t2", "name": "two", "display_name": "Two", "type": "O", "allow_open_invite": true},
            {"id": "t4", "name": "gone", "display_name": "Gone", "type": "O", "delete_at": 9}
        ]),
    )
    .mount(&server)
    .await;
    on(&server, "POST", "teams/t2/members")
        .once(made(json!({"team_id": "t2", "user_id": ME})))
        .await;
    on(&server, "DELETE", format!("teams/t2/members/{ME}"))
        .once(json!({"status": "OK"}))
        .await;
    let (sync, changes) = connected(&server).await;

    sync.send(Request::BrowseTeams);
    let teams = wait_for!(changes, ChangeSet::JoinableTeams(teams) => teams);
    let names: Vec<_> = teams.iter().map(|t| t.display_name.as_str()).collect();
    assert_eq!(
        names,
        ["Two", "Zebra"],
        "teams the user is in and archived ones are left out, the rest by name"
    );

    // The server now counts the user in t2.
    two_teams_on(&server).await;
    sync.send(Request::JoinTeam {
        team_id: "t2".into(),
    });
    wait_for!(changes, ChangeSet::TeamJoined { team_id } if team_id == "t2");
    wait_for!(changes, ChangeSet::Unreads { teams } if teams.iter().any(|t| t.id == "t2"));

    sync.send(Request::LeaveTeam {
        team_id: "t2".into(),
    });
    wait_for!(changes, ChangeSet::Unreads { teams } if teams.len() == 1 && teams[0].id == "t1");
}

#[tokio::test(flavor = "multi_thread")]
async fn an_invite_link_joins_the_team_it_names() {
    let server = server().await;
    on(&server, "POST", "teams/members/invite")
        .and(wiremock::matchers::query_param("invite_id", "abc123"))
        .once(made(json!({"team_id": "t2", "user_id": ME})))
        .await;
    let (sync, changes) = connected(&server).await;
    two_teams_on(&server).await;
    sync.send(Request::JoinTeamByInvite {
        invite_id: "abc123".into(),
    });
    wait_for!(changes, ChangeSet::TeamJoined { team_id } if team_id == "t2");
}

#[tokio::test(flavor = "multi_thread")]
async fn a_refused_join_says_so() {
    let server = server().await;
    on(&server, "POST", "teams/t2/members")
        .answer(refused(
            403,
            "api.context.permissions.app_error",
            "You do not have the appropriate permissions.",
        ))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Request::JoinTeam {
        team_id: "t2".into(),
    });
    next(&changes, |c| {
        matches!(
            c,
            ChangeSet::Failed(matty_sync::CommandError::Server { action: "join team", target, .. })
                if target == "t2"
        )
    })
    .await;
}

#[tokio::test(flavor = "multi_thread")]
async fn email_invites_say_which_went_out() {
    let server = server().await;
    on(&server, "POST", "teams/t1/invite/email")
        .and(wiremock::matchers::query_param("graceful", "true"))
        .once(json!([
            {"email": "ada@example.com", "error": null},
            {"email": "sam@example.com", "error": {
                "id": "api.team.invite_members.already.app_error",
                "message": "This person is already a team member."
            }}
        ]))
        .await;
    let (sync, changes) = connected(&server).await;
    sync.send(Request::InviteByEmail {
        team_id: "t1".into(),
        emails: vec!["ada@example.com".into(), "sam@example.com".into()],
        guest_channels: Vec::new(),
        message: String::new(),
    });
    next(&changes, |c| {
        matches!(c, ChangeSet::Invites { team_id, outcomes }
        if team_id == "t1"
            && outcomes.len() == 2
            && outcomes[0].error.is_none()
            && outcomes[1].error.as_ref().is_some_and(|error| {
                error.message == "This person is already a team member."
            }))
    })
    .await;
}

/// A muted channel's mention that the cache cannot explain fetches the
/// channel's unread posts once; an `@here` there (the user takes those in
/// it) then counts as channel-wide, which the app icon leaves out.
#[tokio::test(flavor = "multi_thread")]
async fn a_muted_channels_unexplained_mention_fetches_its_unread_posts() {
    let server = server().await;
    for mock in [
        get(
            "users/me/teams",
            json!([
                {"id": "t1", "name": "one", "display_name": "One", "type": "O"},
                {"id": "t2", "name": "two", "display_name": "Two", "type": "O"}
            ]),
        ),
        get(
            "users/me/teams/t2/channels",
            json!([{"id": "c2", "team_id": "t2", "type": "O", "name": "c2",
                    "display_name": "C2", "total_msg_count": 3, "total_msg_count_root": 3}]),
        ),
        get(
            &format!("users/{ME}/teams/t2/channels/members"),
            json!([{"channel_id": "c2", "user_id": ME, "msg_count": 2, "mention_count": 1,
                    "msg_count_root": 2, "mention_count_root": 1, "last_viewed_at": 50,
                    "notify_props": {"mark_unread": "mention",
                                     "ignore_channel_mentions": "off"}}]),
        ),
        get(
            "users/me/teams/t2/channels/categories",
            json!({"categories": [{"id": "cat2", "team_id": "t2", "type": "channels",
                    "display_name": "Channels", "channel_ids": ["c2"]}], "order": ["cat2"]}),
        ),
        get(
            &format!("users/{ME}/channels/c2/posts/unread"),
            json!({"order": ["p1"], "posts": {"p1": {"id": "p1", "channel_id": "c2",
                    "user_id": "ada", "root_id": "", "create_at": 100, "update_at": 100,
                    "message": "@here deploy at noon"}}}),
        ),
    ] {
        mock.mount(&server).await;
    }
    let (sync, changes) = spawned(&server);
    wait_for!(
        changes, ChangeSet::Unreads { teams }
            if teams.iter().any(|t| t.id == "t2" && t.mentions == 1 && t.wide_mentions == 1)
    );
    let asked = common::requested(&server)
        .await
        .iter()
        .filter(|path| path.ends_with("/channels/c2/posts/unread"))
        .count();
    assert_eq!(asked, 1);
    drop(sync);
}
