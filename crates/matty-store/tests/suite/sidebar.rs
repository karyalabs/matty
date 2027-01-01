//! Sidebar upserts and snapshots (#28).

use std::collections::HashMap;

use matty_api::models::{
    Channel, ChannelMember, Emoji, Preference, SidebarCategories, SidebarCategory, Team, User,
    UserThread,
};
use matty_model::sidebar::{TeamWithUnreads, UnreadMode, Unreads};
use matty_store::Store;
use matty_store::sidebar::{self, NewPost};
use rusqlite::Connection;

use super::count;

const ME: &str = "me";

fn team(id: &str, name: &str) -> Team {
    Team {
        id: id.into(),
        name: id.into(),
        display_name: name.into(),
        kind: "O".into(),
        ..Team::default()
    }
}

pub(super) fn channel(id: &str, team: &str, kind: &str) -> Channel {
    Channel {
        id: id.into(),
        team_id: team.into(),
        kind: kind.into(),
        name: id.into(),
        display_name: format!("#{id}"),
        ..Channel::default()
    }
}

pub(super) fn member(channel: &str) -> ChannelMember {
    ChannelMember {
        channel_id: channel.into(),
        user_id: ME.into(),
        ..ChannelMember::default()
    }
}

fn user(id: &str, username: &str) -> User {
    User {
        id: id.into(),
        username: username.into(),
        ..User::default()
    }
}

fn thread(id: &str, channel_id: &str, replies: i64, mentions: i64) -> UserThread {
    UserThread {
        id: id.into(),
        unread_replies: replies,
        unread_mentions: mentions,
        post: matty_api::models::Post {
            id: id.into(),
            channel_id: channel_id.into(),
            ..Default::default()
        },
        ..UserThread::default()
    }
}

fn team_row(conn: &Connection, id: &str, mode: UnreadMode) -> TeamWithUnreads {
    sidebar::teams_with_unreads(conn, ME, mode)
        .unwrap()
        .into_iter()
        .find(|t| t.id == id)
        .unwrap()
}

fn category(id: &str, kind: &str, channels: &[&str]) -> SidebarCategory {
    SidebarCategory {
        id: id.into(),
        team_id: "t1".into(),
        kind: kind.into(),
        display_name: id.to_uppercase(),
        channel_ids: channels.iter().map(|c| c.to_string()).collect(),
        ..SidebarCategory::default()
    }
}

#[test]
fn upserts_are_idempotent_and_keep_the_latest_values() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let mut town = channel("town", "t1", "O");
    let mut me_in_town = member("town");
    let preference = Preference {
        user_id: ME.into(),
        category: "display_settings".into(),
        name: "use_military_time".into(),
        value: "false".into(),
    };
    let emoji = Emoji {
        id: "e1".into(),
        name: "party".into(),
        ..Emoji::default()
    };
    let categories = SidebarCategories {
        categories: vec![category("fav", "favorites", &["town"])],
        order: vec!["fav".into()],
    };
    for _ in 0..2 {
        sidebar::upsert_teams(conn, &[team("t1", "One")]).unwrap();
        sidebar::upsert_channels(conn, std::slice::from_ref(&town)).unwrap();
        sidebar::upsert_channel_members(conn, std::slice::from_ref(&me_in_town)).unwrap();
        sidebar::replace_categories(conn, "t1", &categories).unwrap();
        sidebar::upsert_users(conn, &[user("u1", "alice")]).unwrap();
        sidebar::upsert_preferences(conn, std::slice::from_ref(&preference)).unwrap();
        sidebar::upsert_emoji(conn, std::slice::from_ref(&emoji)).unwrap();
    }
    for (table, rows) in [
        ("teams", 1),
        ("channels", 1),
        ("channel_members", 1),
        ("categories", 1),
        ("category_channels", 1),
        ("users", 1),
        ("preferences", 1),
        ("emoji", 1),
    ] {
        assert_eq!(count(conn, table), rows, "{table}");
    }

    // A second write with new values updates in place.
    town.display_name = "Town Square".into();
    me_in_town.mention_count = 4;
    sidebar::upsert_channels(conn, &[town]).unwrap();
    sidebar::upsert_channel_members(conn, &[me_in_town]).unwrap();
    sidebar::upsert_preferences(
        conn,
        &[Preference {
            value: "true".into(),
            ..preference.clone()
        }],
    )
    .unwrap();
    assert_eq!(count(conn, "channels"), 1);
    let snapshot = sidebar::sidebar_snapshot(conn, "t1", ME, UnreadMode::AllPosts).unwrap();
    assert_eq!(snapshot[0].channels[0].display_name, "Town Square");
    assert_eq!(snapshot[0].channels[0].unreads.mentions, 4);
    assert_eq!(
        sidebar::preference(conn, "display_settings", "use_military_time").unwrap(),
        Some("true".into())
    );
    sidebar::delete_preferences(conn, &[preference]).unwrap();
    assert_eq!(count(conn, "preferences"), 0);
}

#[test]
fn unread_math_uses_root_fields_under_crt_and_all_fields_otherwise() {
    let channel = Channel {
        total_msg_count: 120,
        total_msg_count_root: 30,
        ..Channel::default()
    };
    let member = ChannelMember {
        msg_count: 100,
        mention_count: 5,
        msg_count_root: 28,
        mention_count_root: 1,
        urgent_mention_count: 1,
        ..ChannelMember::default()
    };
    assert_eq!(
        matty_model::sidebar::unreads(&channel, &member, UnreadMode::CollapsedThreads),
        Unreads {
            messages: 2,
            mentions: 1,
            urgent_mentions: 1,
            wide_mentions: 0
        }
    );
    assert_eq!(
        matty_model::sidebar::unreads(&channel, &member, UnreadMode::AllPosts),
        Unreads {
            messages: 20,
            mentions: 5,
            urgent_mentions: 1,
            wide_mentions: 0
        }
    );

    // Only replies arrived: unread with CRT off, read with it on.
    let replies_only = ChannelMember {
        msg_count_root: 30,
        mention_count_root: 0,
        ..member.clone()
    };
    assert!(
        !matty_model::sidebar::unreads(&channel, &replies_only, UnreadMode::CollapsedThreads)
            .is_unread()
    );
    assert!(
        matty_model::sidebar::unreads(&channel, &replies_only, UnreadMode::AllPosts).is_unread()
    );

    // A member count ahead of the channel's (events out of order) is not negative.
    let ahead = ChannelMember {
        msg_count: 130,
        ..member
    };
    assert_eq!(
        matty_model::sidebar::unreads(&channel, &ahead, UnreadMode::AllPosts).messages,
        0
    );
}

/// A team with favorites, channels and DMs, and a second team.
fn seeded() -> Store {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    sidebar::upsert_teams(conn, &[team("t1", "Beta"), team("t2", "Alpha")]).unwrap();
    sidebar::upsert_users(
        conn,
        &[user(ME, "me"), user("u1", "alice"), user("u2", "bob")],
    )
    .unwrap();
    let mut town = channel("town", "t1", "O");
    town.total_msg_count = 10;
    town.total_msg_count_root = 6;
    let mut dev = channel("dev", "t1", "P");
    dev.shared = true;
    dev.total_msg_count = 4;
    dev.total_msg_count_root = 4;
    let mut noisy = channel("noisy", "t1", "O");
    noisy.total_msg_count = 50;
    noisy.total_msg_count_root = 50;
    let mut archived = channel("old", "t1", "O");
    archived.delete_at = 1;
    let not_joined = channel("other", "t1", "O");
    let mut dm = channel(&format!("{ME}__u1"), "", "D");
    dm.display_name = String::new();
    dm.total_msg_count = 3;
    dm.total_msg_count_root = 3;
    let self_dm = channel(&format!("{ME}__{ME}"), "", "D");
    let reversed_dm = channel(&format!("u2__{ME}"), "", "D");
    let mut elsewhere = channel("ops", "t2", "O");
    elsewhere.total_msg_count = 7;
    elsewhere.total_msg_count_root = 7;
    sidebar::upsert_channels(
        conn,
        &[
            town,
            dev,
            noisy,
            archived,
            not_joined,
            dm,
            self_dm,
            reversed_dm,
            elsewhere,
        ],
    )
    .unwrap();
    let mut me_town = member("town");
    me_town.msg_count = 7; // 3 unread, all replies but one
    me_town.msg_count_root = 5;
    me_town.mention_count = 2;
    me_town.mention_count_root = 1;
    let mut me_dev = member("dev");
    me_dev.msg_count = 4;
    me_dev.msg_count_root = 4;
    let mut me_noisy = member("noisy");
    me_noisy.msg_count = 40;
    me_noisy.msg_count_root = 40;
    me_noisy.notify_props = HashMap::from([("mark_unread".into(), "mention".into())]);
    let me_ops = member("ops");
    sidebar::upsert_channel_members(
        conn,
        &[
            me_town,
            me_dev,
            me_noisy,
            member("old"),
            member(&format!("{ME}__u1")),
            member(&format!("{ME}__{ME}")),
            member(&format!("u2__{ME}")),
            me_ops,
        ],
    )
    .unwrap();
    sidebar::replace_categories(
        conn,
        "t1",
        &SidebarCategories {
            categories: vec![
                category("chan", "channels", &["town", "noisy", "old", "other"]),
                category("fav", "favorites", &["dev"]),
                category(
                    "dms",
                    "direct_messages",
                    &[
                        &format!("u2__{ME}"),
                        &format!("{ME}__u1"),
                        &format!("{ME}__{ME}"),
                    ],
                ),
            ],
            order: vec!["fav".into(), "chan".into(), "dms".into()],
        },
    )
    .unwrap();
    store
}

#[test]
fn sidebar_snapshot_orders_categories_and_channels_and_names_dms() {
    let store = seeded();
    let sections =
        sidebar::sidebar_snapshot(store.conn(), "t1", ME, UnreadMode::CollapsedThreads).unwrap();
    let layout: Vec<(&str, Vec<&str>)> = sections
        .iter()
        .map(|s| {
            (
                s.kind.as_str(),
                s.channels.iter().map(|c| c.display_name.as_str()).collect(),
            )
        })
        .collect();
    assert_eq!(
        layout,
        vec![
            ("favorites", vec!["#dev"]),
            // Archived and not-joined channels are left out.
            ("channels", vec!["#town", "#noisy"]),
            ("direct_messages", vec!["bob", "alice", "me"]),
        ]
    );
    let dms = &sections[2].channels;
    assert_eq!(dms[0].dm_user_id.as_deref(), Some("u2"));
    assert_eq!(dms[1].dm_user_id.as_deref(), Some("u1"));
    assert_eq!(dms[2].dm_user_id.as_deref(), Some(ME));
    assert!(sections[1].channels[1].muted);
    assert!(!sections[1].channels[0].muted);
    // A shared channel says so; the rest don't.
    assert!(sections[0].channels[0].shared);
    assert!(!sections[1].channels[0].shared);
}

#[test]
fn a_dm_row_carries_the_partners_names_for_the_name_format() {
    let store = seeded();
    let conn = store.conn();
    let mut alice = user("u1", "alice");
    alice.first_name = "Alice".into();
    alice.last_name = "Liddell".into();
    alice.nickname = "Al".into();
    alice.delete_at = 1_700_000_000_000;
    sidebar::upsert_users(conn, &[alice]).unwrap();
    let sections = sidebar::sidebar_snapshot(conn, "t1", ME, UnreadMode::AllPosts).unwrap();
    let dm = sections[2]
        .channels
        .iter()
        .find(|c| c.dm_user_id.as_deref() == Some("u1"))
        .unwrap();
    // The stored name stays the username; the app formats from the parts.
    assert_eq!(dm.display_name, "alice");
    let person = dm.dm_user.as_ref().unwrap();
    assert_eq!(person.id, "u1");
    assert_eq!(person.username, "alice");
    assert_eq!(person.first_name, "Alice");
    assert_eq!(person.last_name, "Liddell");
    assert_eq!(person.nickname, "Al");
    // Deactivated: the app shows an archive box and hides the row once read.
    assert_eq!(person.delete_at, 1_700_000_000_000);
    // Channels other than direct messages carry no person.
    assert!(sections[1].channels.iter().all(|c| c.dm_user.is_none()));
}

#[test]
fn sidebar_snapshot_counts_per_crt_mode() {
    let store = seeded();
    let unread = |mode| {
        let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, mode).unwrap();
        sections
            .iter()
            .flat_map(|s| s.channels.iter())
            .map(|c| (c.id.clone(), (c.unreads.messages, c.unreads.mentions)))
            .collect::<HashMap<_, _>>()
    };
    let crt = unread(UnreadMode::CollapsedThreads);
    let all = unread(UnreadMode::AllPosts);
    assert_eq!(crt["town"], (1, 1));
    assert_eq!(all["town"], (3, 2));
    assert_eq!(crt["dev"], (0, 0));
    assert_eq!(crt["noisy"], (10, 0));
    assert_eq!(crt[&format!("{ME}__u1")], (3, 0));
}

#[test]
fn a_channel_is_active_from_its_newest_post_per_crt_mode_or_its_creation() {
    let store = seeded();
    let conn = store.conn();
    let mut town = channel("town", "t1", "O");
    town.last_post_at = 300; // a reply
    town.last_root_post_at = 200;
    town.create_at = 100;
    let mut fresh = channel(&format!("{ME}__u1"), "", "D");
    fresh.create_at = 500; // no posts yet
    sidebar::upsert_channels(conn, &[town, fresh]).unwrap();
    let active = |mode| {
        let sections = sidebar::sidebar_snapshot(conn, "t1", ME, mode).unwrap();
        sections
            .iter()
            .flat_map(|s| s.channels.iter())
            .map(|c| (c.id.clone(), c.active_at))
            .collect::<HashMap<_, _>>()
    };
    let crt = active(UnreadMode::CollapsedThreads);
    let all = active(UnreadMode::AllPosts);
    assert_eq!(crt["town"], 200);
    assert_eq!(all["town"], 300);
    assert_eq!(crt[&format!("{ME}__u1")], 500);
    // A channel cached before creation times were kept counts from 0.
    assert_eq!(crt["dev"], 0);
}

#[test]
fn a_muted_category_mutes_its_channels() {
    let store = seeded();
    let mut muted = category("chan", "channels", &["town"]);
    muted.muted = true;
    sidebar::upsert_category(store.conn(), "t1", &muted, 1).unwrap();
    let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, UnreadMode::AllPosts).unwrap();
    let chan = sections.iter().find(|s| s.id == "chan").unwrap();
    assert!(chan.muted);
    assert!(chan.channels.iter().all(|c| c.muted));
    assert_eq!(
        chan.channels.len(),
        1,
        "the category's channels were replaced"
    );
}

#[test]
fn teams_with_unreads_orders_and_badges_teams() {
    let store = seeded();
    let conn = store.conn();
    let teams = sidebar::teams_with_unreads(conn, ME, UnreadMode::CollapsedThreads).unwrap();
    let summary: Vec<_> = teams
        .iter()
        .map(|t| (t.id.as_str(), t.has_unreads, t.mentions))
        .collect();
    // No order preference yet: by name. t2's ops has 7 unread.
    assert_eq!(summary, vec![("t2", true, 0), ("t1", true, 1)]);

    sidebar::set_team_order(conn, &["t1".into(), "t2".into()]).unwrap();
    let ids: Vec<_> = sidebar::teams_with_unreads(conn, ME, UnreadMode::AllPosts)
        .unwrap()
        .into_iter()
        .map(|t| (t.id, t.mentions))
        .collect();
    assert_eq!(ids, vec![("t1".into(), 2), ("t2".into(), 0)]);

    // Only a muted channel unread: no unread dot.
    let mut town = member("town");
    town.msg_count = 10;
    town.msg_count_root = 6;
    sidebar::upsert_channel_members(conn, &[town]).unwrap();
    let t1 = team_row(conn, "t1", UnreadMode::CollapsedThreads);
    assert!(!t1.has_unreads, "{t1:?}");
    assert_eq!(t1.icon, 0, "no icon yet");

    // A team with an icon carries its version for the rail (#89).
    let mut icon = team("t1", "Beta");
    icon.last_team_icon_update = 1_700;
    sidebar::upsert_teams(conn, &[icon]).unwrap();
    let t1 = team_row(conn, "t1", UnreadMode::AllPosts);
    assert_eq!(t1.icon, 1_700);
}

#[test]
fn followed_threads_add_to_the_team_badge_with_collapsed_threads() {
    let store = seeded();
    let conn = store.conn();
    // The server lists threads in direct messages under every team; they
    // count toward none.
    let dm = format!("{ME}__u1");
    matty_store::posts::upsert_threads(
        conn,
        "t2",
        &[
            thread("a", "ops", 3, 2),
            thread("b", "ops", 1, 0),
            thread("gone", "ops", 4, 5),
            thread("direct", &dm, 2, 7),
        ],
    )
    .unwrap();
    matty_store::posts::set_following(conn, "gone", false).unwrap();
    let badge = |mode| {
        let t2 = team_row(conn, "t2", mode);
        (t2.has_unreads, t2.mentions)
    };
    assert_eq!(badge(UnreadMode::CollapsedThreads), (true, 2));
    assert_eq!(
        badge(UnreadMode::AllPosts),
        (true, 0),
        "replies count in channels"
    );
}

#[test]
fn deleting_a_channel_or_team_clears_it_from_the_sidebar() {
    let store = seeded();
    let conn = store.conn();
    sidebar::delete_channel(conn, "town").unwrap();
    let sections = sidebar::sidebar_snapshot(conn, "t1", ME, UnreadMode::AllPosts).unwrap();
    assert!(
        sections
            .iter()
            .all(|s| s.channels.iter().all(|c| c.id != "town"))
    );
    sidebar::delete_team(conn, "t1").unwrap();
    assert!(
        sidebar::sidebar_snapshot(conn, "t1", ME, UnreadMode::AllPosts)
            .unwrap()
            .is_empty()
    );
    let teams = sidebar::teams_with_unreads(conn, ME, UnreadMode::AllPosts).unwrap();
    assert_eq!(teams.len(), 1);
}

#[test]
fn a_closed_conversation_leaves_the_sidebar_until_shown_again() {
    let store = seeded();
    let conn = store.conn();
    let set = |value: &str| {
        sidebar::upsert_preferences(
            conn,
            &[matty_api::models::Preference {
                user_id: ME.into(),
                category: "direct_channel_show".into(),
                name: "u1".into(),
                value: value.into(),
            }],
        )
        .unwrap();
    };
    let dms = || -> Vec<String> {
        sidebar::sidebar_snapshot(conn, "t1", ME, UnreadMode::AllPosts)
            .unwrap()
            .into_iter()
            .find(|s| s.kind == "direct_messages")
            .unwrap()
            .channels
            .into_iter()
            .map(|c| c.display_name)
            .collect()
    };
    set("false");
    // Its unread messages show it all the same, as in Mattermost.
    assert_eq!(dms(), vec!["bob", "alice", "me"]);
    sidebar::mark_viewed(conn, &format!("{ME}__u1"), ME, 0, None).unwrap();
    assert_eq!(dms(), vec!["bob", "me"]);
    set("true");
    assert_eq!(dms(), vec!["bob", "alice", "me"]);
    assert_eq!(
        sidebar::show_preference("G", "g1", "", ME),
        Some(("group_channel_show", "g1".to_owned()))
    );
    assert_eq!(sidebar::show_preference("O", "c1", "town", ME), None);
}

#[test]
fn a_category_reads_back_as_the_server_sent_it() {
    let store = seeded();
    let chan = sidebar::category(store.conn(), "chan").unwrap().unwrap();
    assert_eq!(
        chan,
        category("chan", "channels", &["town", "noisy", "old", "other"])
    );
    assert_eq!(sidebar::category(store.conn(), "nope").unwrap(), None);
}

#[test]
fn a_scheme_admin_is_stored_as_a_channel_admin() {
    let store = seeded();
    let conn = store.conn();
    let admin = |roles: &str| ChannelMember {
        roles: roles.into(),
        scheme_admin: true,
        ..member("town")
    };
    for roles in ["channel_user", "channel_user channel_admin"] {
        sidebar::upsert_channel_members(conn, &[admin(roles)]).unwrap();
        let stored = sidebar::channel_member(conn, "town", ME).unwrap().unwrap();
        assert_eq!(stored.roles, "channel_user channel_admin");
    }
}

#[test]
fn links_find_channels_by_team_and_name_and_users_by_username() {
    let store = seeded();
    let conn = store.conn();
    let town = sidebar::channel_by_name(conn, "t1", "town")
        .unwrap()
        .unwrap();
    assert_eq!(town.id, "town");
    assert_eq!(sidebar::channel_by_name(conn, "t2", "town").unwrap(), None);
    assert_eq!(sidebar::channel_by_name(conn, "t1", "nope").unwrap(), None);
    let alice = sidebar::user_by_username(conn, "Alice").unwrap().unwrap();
    assert_eq!(alice.id, "u1");
    assert_eq!(sidebar::user_by_username(conn, "carol").unwrap(), None);
}

#[test]
fn custom_emoji_lists_the_live_ones_by_name() {
    let store = Store::open_in_memory().unwrap();
    let emoji = |id: &str, name: &str, delete_at| Emoji {
        id: id.into(),
        name: name.into(),
        update_at: 5,
        delete_at,
        ..Emoji::default()
    };
    sidebar::upsert_emoji(
        store.conn(),
        &[
            emoji("e1", "zebra", 0),
            emoji("e2", "gone", 9),
            emoji("e3", "apple", 0),
        ],
    )
    .unwrap();
    let names: Vec<(String, String, i64)> = sidebar::custom_emoji(store.conn())
        .unwrap()
        .into_iter()
        .map(|one| (one.id, one.name, one.update_at))
        .collect();
    assert_eq!(
        names,
        [
            ("e3".into(), "apple".into(), 5),
            ("e1".into(), "zebra".into(), 5)
        ]
    );
}

#[test]
fn an_older_version_of_a_channel_does_not_replace_it() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let old = Channel {
        update_at: 1,
        ..channel("c1", "t1", "O")
    };
    let renamed = Channel {
        display_name: "Renamed".into(),
        update_at: 2,
        ..old.clone()
    };
    let posted = Channel {
        total_msg_count: 5,
        ..renamed.clone()
    };
    for (version, now) in [
        (&old, &old),
        (&renamed, &renamed),
        (&old, &renamed),
        // A message leaves the version as it is.
        (&posted, &posted),
    ] {
        sidebar::upsert_channels(conn, std::slice::from_ref(version)).unwrap();
        let kept = sidebar::channel(conn, "c1").unwrap().unwrap();
        assert_eq!(kept.display_name, now.display_name);
        assert_eq!(kept.total_msg_count, now.total_msg_count);
    }
}

#[test]
fn a_group_message_made_a_channel_leaves_the_messages_sections() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let gm = channel("gm", "", "G");
    assert!(!sidebar::upsert_channels(conn, std::slice::from_ref(&gm)).unwrap());
    sidebar::upsert_channel_members(conn, &[member("gm")]).unwrap();
    for team_id in ["t1", "t2"] {
        let mut dms = category(&format!("dms-{team_id}"), "direct_messages", &["gm"]);
        dms.team_id = team_id.into();
        sidebar::replace_categories(
            conn,
            team_id,
            &SidebarCategories {
                order: vec![dms.id.clone()],
                categories: vec![dms],
            },
        )
        .unwrap();
    }
    assert!(sidebar::upsert_channels(conn, &[channel("gm", "t2", "P")]).unwrap());
    let shown = |team_id| {
        sidebar::sidebar_snapshot(conn, team_id, ME, UnreadMode::AllPosts)
            .unwrap()
            .iter()
            .flat_map(|section| section.channels.iter().map(|c| c.id.clone()))
            .collect::<Vec<_>>()
    };
    assert!(shown("t1").is_empty());
    // Its own team's categories come from the server.
    assert!(shown("t2").is_empty());
    assert_eq!(count(conn, "category_channels"), 0);
    // A later write of the same channel moves nothing.
    assert!(!sidebar::upsert_channels(conn, &[channel("gm", "t2", "P")]).unwrap());
}

#[test]
fn a_person_is_in_the_sidebar_through_a_direct_or_group_message() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    sidebar::upsert_users(conn, &[user("u3", "grace"), user("u4", "linus")]).unwrap();
    let direct = Channel {
        name: format!("{ME}__u2"),
        ..channel("dm", "", "D")
    };
    let group = Channel {
        display_name: "ada, grace, me".into(),
        ..channel("gm", "", "G")
    };
    sidebar::upsert_channels(conn, &[direct, group]).unwrap();
    let found = |id| sidebar::in_sidebar(conn, id).unwrap();
    assert!(
        found("u2"),
        "a direct message, even with someone not cached"
    );
    assert!(found("u3"), "a group message, by username");
    assert!(!found("u4") && !found("u5"));
}

#[test]
fn a_full_team_load_forgets_channels_left_while_away() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    sidebar::upsert_channels(
        conn,
        &[
            channel("kept", "t1", "O"),
            channel("gone", "t1", "P"),
            channel("other-team", "t2", "O"),
        ],
    )
    .unwrap();
    sidebar::upsert_channel_members(
        conn,
        &[member("kept"), member("gone"), member("other-team")],
    )
    .unwrap();
    let forgot = sidebar::forget_other_memberships(conn, "t1", ME, &[member("kept")]).unwrap();
    assert_eq!(forgot, 1);
    // Only the team's own channels are weighed.
    assert_eq!(count(conn, "channel_members"), 2);
    sidebar::replace_categories(
        conn,
        "t1",
        &SidebarCategories {
            categories: vec![category("chan", "channels", &["kept", "gone"])],
            order: vec!["chan".into()],
        },
    )
    .unwrap();
    let snapshot = sidebar::sidebar_snapshot(conn, "t1", ME, UnreadMode::AllPosts).unwrap();
    let ids: Vec<_> = snapshot[0].channels.iter().map(|c| c.id.as_str()).collect();
    assert_eq!(ids, ["kept"]);
}

/// A team load sent before another client read the channel lands after
/// the read: its older membership keeps the read. A membership the server
/// changed since (a post marked unread elsewhere) still wins.
#[test]
fn an_older_membership_keeps_a_newer_read() {
    let store = seeded();
    let conn = store.conn();
    let stale = ChannelMember {
        last_viewed_at: 50,
        last_update_at: 50,
        msg_count: 7,
        mention_count: 2,
        ..member("town")
    };
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&stale)).unwrap();
    sidebar::mark_viewed(conn, "town", ME, 100, Some(100)).unwrap();
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&stale)).unwrap();
    let read = sidebar::channel_member(conn, "town", ME).unwrap().unwrap();
    assert_eq!(
        (read.last_viewed_at, read.mention_count, read.msg_count),
        (100, 0, 10)
    );

    let marked_unread = ChannelMember {
        last_viewed_at: 40,
        last_update_at: 120,
        msg_count: 6,
        mention_count: 1,
        ..member("town")
    };
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&marked_unread)).unwrap();
    let unread = sidebar::channel_member(conn, "town", ME).unwrap().unwrap();
    assert_eq!(
        (
            unread.last_viewed_at,
            unread.mention_count,
            unread.msg_count
        ),
        (40, 1, 6)
    );
}

/// The server sent its answer before a mention whose event was faster.
#[test]
fn a_membership_from_before_a_mention_does_not_take_it_back() {
    let store = seeded();
    let conn = store.conn();
    let before = ChannelMember {
        last_viewed_at: 50,
        last_update_at: 50,
        msg_count: 7,
        ..member("town")
    };
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&before)).unwrap();
    let mention = NewPost {
        create_at: 60,
        mentions_me: true,
        ..NewPost::default()
    };
    sidebar::count_post(conn, "town", ME, &mention).unwrap();
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&before)).unwrap();
    let member = sidebar::channel_member(conn, "town", ME).unwrap().unwrap();
    assert_eq!((member.mention_count, member.msg_count), (1, 7));
}

/// The user reads a channel here while its newest post is still unknown, and
/// the server has both read. Its membership has the post's time, which is
/// before the read here and before the last mention's.
#[test]
fn a_membership_that_read_more_replaces_a_read_made_here() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let channel = |total| Channel {
        id: "c1".into(),
        team_id: "t1".into(),
        kind: "O".into(),
        last_post_at: 1_000 + total,
        total_msg_count: total,
        total_msg_count_root: total,
        ..Channel::default()
    };
    let member = |seen, viewed_at| ChannelMember {
        channel_id: "c1".into(),
        user_id: "me".into(),
        msg_count: seen,
        msg_count_root: seen,
        last_viewed_at: viewed_at,
        last_update_at: viewed_at,
        ..ChannelMember::default()
    };
    sidebar::upsert_channels(conn, &[channel(4)]).unwrap();
    sidebar::upsert_channel_members(conn, &[member(4, 1_004)]).unwrap();
    let mention = NewPost {
        create_at: 1_020,
        is_root: true,
        mentions_me: true,
        ..NewPost::default()
    };
    sidebar::count_post(conn, "c1", "me", &mention).unwrap();
    sidebar::mark_viewed(conn, "c1", "me", 9_000, None).unwrap();
    sidebar::upsert_channels(conn, &[channel(6)]).unwrap();
    sidebar::upsert_channel_members(conn, &[member(6, 1_006)]).unwrap();
    let here = sidebar::channel_member(conn, "c1", "me").unwrap().unwrap();
    assert_eq!((here.msg_count, here.msg_count_root), (6, 6));
}

/// The server counts a post, and the user's read of it, before it tells of the
/// post. A membership asked for in between is ahead of the channel.
#[test]
fn a_membership_ahead_of_my_posts_does_not_count_them_twice() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let channel = Channel {
        id: "c1".into(),
        total_msg_count: 5,
        total_msg_count_root: 5,
        ..Channel::default()
    };
    sidebar::upsert_channels(conn, &[channel]).unwrap();
    let ahead = ChannelMember {
        channel_id: "c1".into(),
        user_id: "me".into(),
        msg_count: 7,
        msg_count_root: 7,
        last_viewed_at: 11,
        last_update_at: 11,
        ..ChannelMember::default()
    };
    sidebar::upsert_channel_members(conn, &[ahead]).unwrap();
    let post = |create_at, by_me| {
        let post = NewPost {
            create_at,
            is_root: true,
            by_me,
            sent_here: by_me,
            ..NewPost::default()
        };
        sidebar::count_post(conn, "c1", "me", &post).unwrap();
        let channel = sidebar::channel(conn, "c1").unwrap().unwrap();
        let member = sidebar::channel_member(conn, "c1", "me").unwrap().unwrap();
        channel.total_msg_count - member.msg_count
    };
    assert_eq!(post(10, true), -1, "another post is still on its way");
    assert_eq!(post(11, false), 0, "it was read too");
    assert_eq!(post(12, true), 0);
    assert_eq!(post(13, false), 1, "one that is not");
}

/// Opening a channel in Matty reads it at the local clock's time. A clock
/// running ahead must not order that read after a later change the server
/// made, such as a post marked unread in another client.
#[test]
fn a_fast_local_clock_cannot_hide_a_later_mark_unread() {
    let store = seeded();
    let conn = store.conn();
    let known = ChannelMember {
        last_viewed_at: 50,
        last_update_at: 50,
        msg_count: 7,
        mention_count: 2,
        ..member("town")
    };
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&known)).unwrap();
    // Read here, by a clock ten seconds fast.
    sidebar::mark_viewed(conn, "town", ME, 10_100, None).unwrap();
    // Marked unread elsewhere at server time 200, before the local "now".
    let marked_unread = ChannelMember {
        last_viewed_at: 60,
        last_update_at: 200,
        msg_count: 9,
        mention_count: 1,
        ..member("town")
    };
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&marked_unread)).unwrap();
    let member = sidebar::channel_member(conn, "town", ME).unwrap().unwrap();
    assert_eq!(
        (
            member.last_viewed_at,
            member.mention_count,
            member.msg_count
        ),
        (60, 1, 9)
    );
}

/// Followed threads in a channel the user left, or that was archived,
/// count nowhere, as the server's thread list leaves them out.
#[test]
fn threads_in_left_or_archived_channels_do_not_count() {
    let store = seeded();
    let conn = store.conn();
    matty_store::posts::upsert_threads(
        conn,
        "t1",
        &[
            thread("here", "town", 1, 1),
            thread("archived", "old", 1, 1),
            thread("left", "dev", 1, 1),
            thread("never", "other", 1, 1),
            thread("orphan", "gone-before", 1, 1),
        ],
    )
    .unwrap();
    sidebar::delete_channel(conn, "dev").unwrap();
    let listed: Vec<String> = matty_store::posts::threads(conn, "t1", true, 10)
        .unwrap()
        .into_iter()
        .map(|thread| thread.id)
        .collect();
    assert_eq!(listed, ["here"]);
    assert!(
        matty_store::posts::thread_team(conn, "left")
            .unwrap()
            .is_none(),
        "leaving drops the channel's threads"
    );
    let t1 = team_row(conn, "t1", UnreadMode::CollapsedThreads);
    // Town's own root mention, and the one thread mention left.
    assert_eq!(t1.mentions, 2);
}

/// The muted channels with unread mentions, by membership or category,
/// and their unread posts, for telling channel-wide mentions apart.
#[test]
fn muted_channels_with_mentions_list_their_unread_posts() {
    let store = seeded();
    let conn = store.conn();
    let mut noisy = member("noisy");
    noisy.msg_count = 40;
    noisy.msg_count_root = 40;
    noisy.mention_count = 1;
    noisy.mention_count_root = 1;
    noisy.last_viewed_at = 100;
    noisy.notify_props = HashMap::from([("mark_unread".into(), "mention".into())]);
    sidebar::upsert_channel_members(conn, &[noisy]).unwrap();
    let muted = store.muted_mentions(ME, UnreadMode::AllPosts).unwrap();
    assert_eq!(
        muted
            .iter()
            .map(|m| (m.channel_id.as_str(), m.team_id.as_str(), m.mentions))
            .collect::<Vec<_>>(),
        [("noisy", "t1", 1)],
        "town has mentions but is not muted"
    );
    let post = |id: &str, user: &str, at: i64, root: &str| matty_api::models::Post {
        id: id.into(),
        channel_id: "noisy".into(),
        user_id: user.into(),
        root_id: root.into(),
        create_at: at,
        message: format!("{id} @here"),
        ..Default::default()
    };
    matty_store::posts::insert_posts(
        conn,
        &[
            post("seen", "u1", 90, ""),
            post("new", "u1", 110, ""),
            post("reply", "u1", 120, "new"),
            post("mine", ME, 130, ""),
        ],
    )
    .unwrap();
    let unread = |roots_only| {
        matty_store::posts::unread_messages(conn, "noisy", ME, 100, roots_only, 10).unwrap()
    };
    assert_eq!(unread(false), ["reply @here", "new @here"]);
    assert_eq!(unread(true), ["new @here"]);
}

#[test]
fn a_membership_that_read_more_does_not_take_a_mention_back() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    let channel = |total| Channel {
        id: "c1".into(),
        team_id: "t1".into(),
        kind: "O".into(),
        last_post_at: 1_000 + total,
        total_msg_count: total,
        total_msg_count_root: total,
        ..Channel::default()
    };
    let member = |seen, at| ChannelMember {
        channel_id: "c1".into(),
        user_id: "me".into(),
        msg_count: seen,
        msg_count_root: seen,
        last_viewed_at: at,
        last_update_at: at,
        ..ChannelMember::default()
    };
    sidebar::upsert_channels(conn, &[channel(5)]).unwrap();
    sidebar::upsert_channel_members(conn, &[member(5, 1_005)]).unwrap();
    // View here; post 6 (made before the view) has its event after it.
    sidebar::mark_viewed(conn, "c1", "me", 1_007, None).unwrap();
    let p = |at, m| NewPost {
        create_at: at,
        is_root: true,
        mentions_me: m,
        ..NewPost::default()
    };
    sidebar::count_post(conn, "c1", "me", &p(1_006, false)).unwrap();
    // server computes membership (6 read, no mention) here; then a mention.
    sidebar::count_post(conn, "c1", "me", &p(1_020, true)).unwrap();
    sidebar::upsert_channel_members(conn, &[member(6, 1_006)]).unwrap();
    let m = sidebar::channel_member(conn, "c1", "me").unwrap().unwrap();
    assert_eq!(m.mention_count, 1, "mention lost: {m:?}");
}

#[test]
fn my_post_counts_before_posts_read_elsewhere() {
    let store = Store::open_in_memory().unwrap();
    let conn = store.conn();
    sidebar::upsert_channels(
        conn,
        &[Channel {
            id: "c1".into(),
            total_msg_count: 5,
            total_msg_count_root: 5,
            ..Channel::default()
        }],
    )
    .unwrap();
    sidebar::upsert_channel_members(
        conn,
        &[ChannelMember {
            channel_id: "c1".into(),
            user_id: "me".into(),
            msg_count: 6,
            msg_count_root: 6,
            ..ChannelMember::default()
        }],
    )
    .unwrap();
    for (at, by_me) in [(12, true), (11, false)] {
        sidebar::count_post(
            conn,
            "c1",
            "me",
            &NewPost {
                create_at: at,
                is_root: true,
                by_me,
                ..NewPost::default()
            },
        )
        .unwrap();
    }
    let c = sidebar::channel(conn, "c1").unwrap().unwrap();
    let m = sidebar::channel_member(conn, "c1", "me").unwrap().unwrap();
    assert_eq!((c.total_msg_count, m.msg_count), (7, 7));
}

/// A mention counted here has the post's time, which can be past the time the
/// server gave its own change, when its clocks differ. Its membership still
/// brings the mentions that were missed.
#[test]
fn a_membership_with_more_mentions_since_the_same_view_brings_them() {
    let store = seeded();
    let conn = store.conn();
    let known = ChannelMember {
        last_viewed_at: 50,
        last_update_at: 50,
        mention_count: 0,
        ..member("town")
    };
    sidebar::upsert_channel_members(conn, std::slice::from_ref(&known)).unwrap();
    let mention = NewPost {
        create_at: 100,
        is_root: true,
        mentions_me: true,
        ..NewPost::default()
    };
    sidebar::count_post(conn, "town", ME, &mention).unwrap();
    let mentions = |count| {
        let answer = ChannelMember {
            last_update_at: 99,
            mention_count: count,
            ..known.clone()
        };
        sidebar::upsert_channel_members(conn, &[answer]).unwrap();
        let member = sidebar::channel_member(conn, "town", ME).unwrap().unwrap();
        member.mention_count
    };
    assert_eq!(mentions(0), 1, "from before the mention");
    assert_eq!(mentions(2), 2, "one was missed");
}
