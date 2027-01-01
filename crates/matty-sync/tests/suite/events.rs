//! Applying WebSocket events to the store (#36). Each test starts from the
//! same small cache, sends events through the engine, and checks the store
//! and the change sets.

use crate::common::{ME, all, on, spawned_over, wait_for};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use matty_api::models::{
    Channel, ChannelMember, ChannelUnreadAt, Draft, Post, Preference, Reaction, SidebarCategories,
    SidebarCategory, Team, User, UserThread,
};
use matty_api::ws::{PluginNotice, Posted, ThreadReadChanged, WsEvent};
use matty_model::sidebar::UnreadMode;
use matty_store::sidebar;
use matty_store::{Store, posts};
use matty_sync::{ChangeSet, Command};

pub(crate) fn post(id: &str, channel: &str, root: &str, user: &str, at: i64) -> Post {
    Post {
        id: id.into(),
        channel_id: channel.into(),
        root_id: root.into(),
        user_id: user.into(),
        create_at: at,
        update_at: at,
        message: format!("post {id}"),
        ..Post::default()
    }
}

/// `me`'s team t1 with channel c1 (2 posts, read) and a DM with u2, both in
/// one category; root post r1 in c1.
pub(crate) fn cache(dir: &Path, me: &str) -> PathBuf {
    let path = dir.join("account.sqlite");
    let store = Store::open(&path).unwrap();
    let conn = store.conn();
    sidebar::upsert_teams(
        conn,
        &[Team {
            id: "t1".into(),
            name: "one".into(),
            display_name: "One".into(),
            ..Team::default()
        }],
    )
    .unwrap();
    sidebar::upsert_users(
        conn,
        &[User {
            id: "u2".into(),
            username: "ada".into(),
            ..User::default()
        }],
    )
    .unwrap();
    let channel = |id: &str, team: &str, kind: &str, name: &str| Channel {
        id: id.into(),
        team_id: team.into(),
        kind: kind.into(),
        name: name.into(),
        display_name: id.into(),
        total_msg_count: 2,
        total_msg_count_root: 2,
        ..Channel::default()
    };
    sidebar::upsert_channels(
        conn,
        &[
            channel("c1", "t1", "O", "c1"),
            channel("dm", "", "D", "me__u2"),
        ],
    )
    .unwrap();
    let member = |channel: &str| ChannelMember {
        channel_id: channel.into(),
        user_id: me.into(),
        msg_count: 2,
        msg_count_root: 2,
        ..ChannelMember::default()
    };
    sidebar::upsert_channel_members(conn, &[member("c1"), member("dm")]).unwrap();
    sidebar::replace_categories(
        conn,
        "t1",
        &SidebarCategories {
            categories: vec![SidebarCategory {
                id: "cat".into(),
                team_id: "t1".into(),
                kind: "channels".into(),
                display_name: "Channels".into(),
                channel_ids: vec!["c1".into(), "dm".into()],
                ..SidebarCategory::default()
            }],
            order: vec!["cat".into()],
        },
    )
    .unwrap();
    posts::insert_posts(conn, &[post("r1", "c1", "", "u2", 10)]).unwrap();
    posts::set_cursor(conn, "me", me).unwrap();
    path
}

/// Sends `commands` to an engine over the cache, lets it finish, and
/// returns every change set it published and the store it left.
async fn run(commands: Vec<Command>) -> (Vec<ChangeSet>, Store, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path(), ME);
    let sync = matty_sync::spawn(Store::open(&path).unwrap()).unwrap();
    let changes = sync.subscribe();
    for command in commands {
        sync.send(command);
    }
    // The engine drains its queue before it stops and closes the stream.
    drop(sync);
    let mut seen = Vec::new();
    // Only a guard against a hung engine: on a busy Windows runner, SQLite
    // writes alone took longer than 5 s (merge queue run 48190448046).
    tokio::time::timeout(Duration::from_secs(60), async {
        while let Ok(change) = changes.recv().await {
            seen.push(change);
        }
    })
    .await
    .unwrap();
    (seen, Store::open(&path).unwrap(), dir)
}

fn event(event: WsEvent) -> Command {
    Command::Event(Box::new(event))
}

pub(crate) fn posted(post: Post, mentions: &[&str]) -> Command {
    event(WsEvent::Posted(Box::new(Posted {
        post,
        mentions: mentions.iter().map(|m| (*m).to_owned()).collect(),
        ..Posted::default()
    })))
}

/// The event for a thread u2 started, with one reply.
fn thread_updated(id: &str, channel: &str, unread_replies: i64, unread_mentions: i64) -> Command {
    event(WsEvent::ThreadUpdated {
        thread: Box::new(UserThread {
            id: id.into(),
            reply_count: 1,
            last_reply_at: 30,
            unread_replies,
            unread_mentions,
            post: post(id, channel, "", "u2", 10),
            ..UserThread::default()
        }),
    })
}

fn open(channel: &str) -> Command {
    Command::OpenChannel {
        channel_id: channel.into(),
    }
}

fn unreads(store: &Store, channel: &str, mode: UnreadMode) -> (i64, i64) {
    let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, mode).unwrap();
    let row = sections[0]
        .channels
        .iter()
        .find(|c| c.id == channel)
        .unwrap();
    (row.unreads.messages, row.unreads.mentions)
}

fn last_posts(seen: &[ChangeSet], channel: &str) -> Vec<String> {
    seen.iter()
        .rev()
        .find_map(|c| match c {
            ChangeSet::Posts { channel_id, posts } if channel_id == channel => {
                Some(posts.iter().map(|p| p.id.clone()).collect())
            }
            _ => None,
        })
        .unwrap_or_default()
}

fn has_sidebar(seen: &[ChangeSet]) -> bool {
    seen.iter()
        .any(|c| matches!(c, ChangeSet::Sidebar { team_id, .. } if team_id == "t1"))
}

#[tokio::test]
async fn posted_stores_counts_and_publishes() {
    let (seen, store, _dir) = run(vec![
        open("c1"),
        posted(post("p2", "c1", "", "u2", 20), &[ME]),
        posted(post("reply", "c1", "r1", "u2", 30), &[]),
    ])
    .await;
    assert_eq!(last_posts(&seen, "c1"), ["r1", "p2", "reply"]);
    assert!(has_sidebar(&seen));
    assert!(seen.iter().any(|c| matches!(c, ChangeSet::Unreads { .. })));
    // Two new posts, one a root; one mention, in a root post.
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (2, 1));
    assert_eq!(unreads(&store, "c1", UnreadMode::CollapsedThreads), (1, 1));
    assert_eq!(
        posts::post(store.conn(), "r1")
            .unwrap()
            .unwrap()
            .reply_count,
        1
    );
}

/// What the user may do is asked for once, so a change made while the app
/// runs has to come from the events.
#[tokio::test]
async fn new_roles_reach_the_app() {
    let (seen, store, _dir) = run(vec![
        event(WsEvent::UserRoleUpdated {
            user_id: "u2".into(),
            roles: "system_user system_admin".into(),
        }),
        event(WsEvent::RoleUpdated(Box::new(matty_api::models::Role {
            name: "channel_user".into(),
            permissions: vec!["create_post".into()],
        }))),
    ])
    .await;
    let users = all!(seen, ChangeSet::Users(users) => users);
    assert_eq!(users[0][0].roles, "system_user system_admin");
    let stored = sidebar::users(store.conn(), &["u2".into()]).unwrap();
    assert_eq!(stored[0].roles, "system_user system_admin");
    let roles = all!(seen, ChangeSet::Roles(roles) => roles);
    assert_eq!(roles[0][0].permissions, ["create_post"]);
}

/// Opened or burned on another device, a burn-on-read message is so here.
#[tokio::test]
async fn a_burn_on_read_message_follows_the_users_other_devices() {
    let burn = |message: &str, expire_at| Post {
        kind: "burn_on_read".into(),
        message: message.into(),
        metadata: matty_api::models::PostMetadata {
            expire_at,
            ..Default::default()
        },
        ..post("b1", "c1", "", "u2", 20)
    };
    let (_, store, _dir) = run(vec![
        posted(burn("", 0), &[]),
        event(WsEvent::PostRevealed(Box::new(burn("The door code", 90)))),
        // One this device never had is nothing to show.
        event(WsEvent::PostBurned {
            post_id: "unknown".into(),
        }),
    ])
    .await;
    let shown = posts::post(store.conn(), "b1").unwrap().unwrap();
    assert_eq!(shown.message, "The door code");
    assert_eq!(shown.metadata.expire_at, 90);

    let (_, store, _dir) = run(vec![
        posted(burn("The door code", 90), &[]),
        event(WsEvent::PostBurned {
            post_id: "b1".into(),
        }),
    ])
    .await;
    assert!(posts::post(store.conn(), "b1").unwrap().unwrap().delete_at > 0);
}

/// The server leaves "joined the channel" and its like out of a channel's
/// message counts, so the channel is not unread because of one. The mention
/// of someone who was added still counts.
#[tokio::test]
async fn joins_and_leaves_are_not_unread_messages() {
    let system = |id: &str, kind: &str, at: i64| Post {
        kind: kind.into(),
        ..post(id, "c1", "", "u2", at)
    };
    let (_, store, _dir) = run(vec![
        posted(system("j1", "system_join_channel", 20), &[]),
        posted(system("j2", "system_leave_channel", 30), &[]),
        posted(system("j3", "system_add_to_channel", 40), &[ME]),
    ])
    .await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (0, 1));
    assert_eq!(unreads(&store, "c1", UnreadMode::CollapsedThreads), (0, 1));
    // The channel still moves up a list sorted by its newest post.
    let channel = sidebar::channel(store.conn(), "c1").unwrap().unwrap();
    assert_eq!(channel.last_post_at, 40);
}

/// With no server to ask, a mention that the membership may already hold
/// is still counted: one too many is put right by the next load, one lost
/// is a mention nobody sees.
#[tokio::test]
async fn a_mention_is_never_dropped_while_the_server_cannot_be_asked() {
    let (_, store, _dir) = run(vec![
        // Read elsewhere: the server moves the membership to the newest post.
        event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 20)]),
        }),
        posted(post("p2", "c1", "", "u2", 20), &[ME]),
    ])
    .await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (1, 1));
}

#[tokio::test]
async fn my_own_post_counts_as_read() {
    let (_, store, _dir) = run(vec![posted(post("mine", "c1", "", ME, 20), &[])]).await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (0, 0));
    let channel = sidebar::channel(store.conn(), "c1").unwrap().unwrap();
    assert_eq!((channel.total_msg_count, channel.last_post_at), (3, 20));
}

/// A page of the channel's posts can bring a post before its event does. It
/// is still counted and told of, once.
#[tokio::test]
async fn a_post_loaded_before_its_event_still_counts() {
    // The cache has `r1`, newer than the channel's last post.
    let r1 = || posted(post("r1", "c1", "", "u2", 10), &[ME]);
    let (seen, store, _dir) = run(vec![r1(), r1()]).await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (1, 1));
    let arrived = seen.iter().filter(|c| matches!(c, ChangeSet::Arrived(_)));
    assert_eq!(arrived.count(), 1);
}

#[tokio::test]
async fn posts_from_others_arrive_for_notifications_once() {
    let p2 = post("p2", "c1", "", "u2", 20);
    let (seen, _store, _dir) = run(vec![
        posted(p2.clone(), &[ME]),
        posted(p2, &[ME]),
        posted(post("mine", "c1", "", ME, 30), &[]),
    ])
    .await;
    let arrived = all!(seen, ChangeSet::Arrived(arrived) => arrived);
    // The duplicate and the user's own post do not arrive.
    assert_eq!(arrived.len(), 1);
    assert_eq!(arrived[0].post.id, "p2");
    assert!(arrived[0].mentioned);
    assert!(!arrived[0].followed);
}

#[tokio::test]
async fn a_webhook_posting_as_me_arrives_for_notifications() {
    let mut hook = post("hook", "c1", "", ME, 20);
    hook.props
        .insert("from_webhook".into(), serde_json::json!("true"));
    let (seen, _store, _dir) = run(vec![posted(hook, &[])]).await;
    let arrived = all!(seen, ChangeSet::Arrived(arrived) => arrived.post.id.as_str());
    assert_eq!(arrived, ["hook"]);
}

#[tokio::test]
async fn a_duplicate_posted_is_a_no_op() {
    let p2 = post("p2", "c1", "", "u2", 20);
    let (_, store, _dir) = run(vec![posted(p2.clone(), &[ME]), posted(p2, &[ME])]).await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (1, 1));
}

#[tokio::test]
async fn an_edit_before_its_post_counts_once_and_keeps_the_edit() {
    let original = post("p2", "c1", "", "u2", 20);
    let edited = Post {
        message: "edited".into(),
        edit_at: 25,
        update_at: 25,
        ..original.clone()
    };
    let (_, store, _dir) = run(vec![
        event(WsEvent::PostEdited(Box::new(edited))),
        posted(original, &[]),
    ])
    .await;
    let stored = posts::post(store.conn(), "p2").unwrap().unwrap();
    assert_eq!(stored.message, "edited");
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (1, 0));
}

/// #1904: pinning, unpinning and deleting a pinned post move the
/// header's pinned count; an edit that leaves the pin alone doesn't.
#[tokio::test]
async fn pins_move_the_pinned_count() {
    let original = post("p2", "c1", "", "u2", 20);
    let pinned = Post {
        is_pinned: true,
        update_at: 21,
        ..original.clone()
    };
    let reworded = Post {
        message: "edited".into(),
        update_at: 22,
        ..pinned.clone()
    };
    let deleted = Post {
        delete_at: 23,
        ..reworded.clone()
    };
    let (seen, _store, _dir) = run(vec![
        posted(original, &[]),
        event(WsEvent::PostEdited(Box::new(pinned))),
        event(WsEvent::PostEdited(Box::new(reworded))),
        event(WsEvent::PostDeleted(Box::new(deleted))),
    ])
    .await;
    let moves =
        all!(seen, ChangeSet::PinCount { channel_id, delta } if channel_id == "c1" => *delta);
    assert_eq!(moves, [1, -1]);
}

#[tokio::test]
async fn edits_and_deletes_change_the_window() {
    let edited = Post {
        message: "changed".into(),
        edit_at: 11,
        ..post("r1", "c1", "", "u2", 10)
    };
    let (seen, store, _dir) = run(vec![
        open("c1"),
        posted(post("reply", "c1", "r1", "u2", 30), &[]),
        event(WsEvent::PostEdited(Box::new(edited))),
        event(WsEvent::PostDeleted(Box::new(Post {
            delete_at: 40,
            ..post("reply", "c1", "r1", "u2", 30)
        }))),
        // Unknown: ignored.
        event(WsEvent::PostDeleted(Box::new(post(
            "ghost", "c1", "", "u2", 1,
        )))),
    ])
    .await;
    assert_eq!(last_posts(&seen, "c1"), ["r1"]);
    let root = posts::post(store.conn(), "r1").unwrap().unwrap();
    assert_eq!((root.message.as_str(), root.reply_count), ("changed", 0));
    assert!(posts::post(store.conn(), "ghost").unwrap().is_none());
}

#[tokio::test]
async fn a_deleted_root_takes_its_replies() {
    let (_, store, _dir) = run(vec![
        open("c1"),
        posted(post("root", "c1", "", "u2", 50), &[]),
        posted(post("answer", "c1", "root", "u2", 60), &[]),
        event(WsEvent::PostDeleted(Box::new(Post {
            delete_at: 70,
            ..post("root", "c1", "", "u2", 50)
        }))),
    ])
    .await;
    let answer = posts::post(store.conn(), "answer").unwrap().unwrap();
    assert_ne!(answer.delete_at, 0, "the server deleted it with its root");
    assert!(posts::thread(store.conn(), "root").unwrap().is_empty());
}

#[tokio::test]
async fn reactions_follow_their_post() {
    let thumbs = Reaction {
        user_id: "u2".into(),
        post_id: "r1".into(),
        emoji_name: "+1".into(),
        create_at: 5,
    };
    let (seen, store, _dir) = run(vec![
        open("c1"),
        event(WsEvent::ReactionAdded(thumbs.clone())),
        event(WsEvent::ReactionAdded(Reaction {
            post_id: "unknown".into(),
            ..thumbs.clone()
        })),
    ])
    .await;
    assert!(seen.iter().any(
        |c| matches!(c, ChangeSet::Posts { posts, .. } if posts[0].metadata.reactions.len() == 1)
    ));
    assert_eq!(
        posts::reactions(store.conn(), "r1").unwrap(),
        std::slice::from_ref(&thumbs)
    );
    let (_, store, _dir) = run(vec![event(WsEvent::ReactionRemoved(thumbs))]).await;
    assert!(posts::reactions(store.conn(), "r1").unwrap().is_empty());
}

#[tokio::test]
async fn only_others_reacting_to_my_posts_notify() {
    let reaction = |user: &str, post: &str| Reaction {
        user_id: user.into(),
        post_id: post.into(),
        emoji_name: "tada".into(),
        create_at: 5,
    };
    let (seen, _, _dir) = run(vec![
        posted(post("mine", "c1", "", ME, 20), &[]),
        event(WsEvent::ReactionAdded(reaction("u2", "mine"))),
        // A repeat of the same reaction doesn't notify again.
        event(WsEvent::ReactionAdded(reaction("u2", "mine"))),
        event(WsEvent::ReactionAdded(reaction(ME, "mine"))),
        event(WsEvent::ReactionAdded(reaction("u3", "r1"))),
    ])
    .await;
    let reacted = all!(seen, ChangeSet::Reacted(reacted) => reacted);
    assert_eq!(reacted.len(), 1);
    assert_eq!(reacted[0].post.id, "mine");
    assert_eq!(reacted[0].reaction.user_id, "u2");
}

#[tokio::test]
async fn viewed_and_unread_events_move_the_read_position() {
    let (_, store, _dir) = run(vec![
        posted(post("p2", "c1", "", "u2", 20), &[ME]),
        posted(post("p3", "dm", "", "u2", 21), &[ME]),
        event(WsEvent::ChannelViewed {
            channel_id: "c1".into(),
        }),
        event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("dm".to_owned(), 30)]),
        }),
    ])
    .await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (0, 0));
    assert_eq!(unreads(&store, "dm", UnreadMode::AllPosts), (0, 0));

    let (_, store, _dir) = run(vec![event(WsEvent::PostUnread {
        channel_id: "c1".into(),
        unread: ChannelUnreadAt {
            last_viewed_at: 9,
            msg_count: 1,
            msg_count_root: 1,
            mention_count: 1,
            mention_count_root: 1,
            ..ChannelUnreadAt::default()
        },
    })])
    .await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (1, 1));
}

#[tokio::test]
async fn channel_changes() {
    let renamed = Channel {
        display_name: "Renamed".into(),
        ..sidebar::channel(
            Store::open(&cache(tempfile::tempdir().unwrap().path(), ME))
                .unwrap()
                .conn(),
            "c1",
        )
        .unwrap()
        .unwrap()
    };
    let (seen, store, _dir) = run(vec![
        event(WsEvent::ChannelUpdated(Box::new(renamed))),
        event(WsEvent::ChannelMemberUpdated(Box::new(ChannelMember {
            channel_id: "c1".into(),
            user_id: ME.into(),
            msg_count: 2,
            msg_count_root: 2,
            notify_props: HashMap::from([("mark_unread".to_owned(), "mention".to_owned())]),
            ..ChannelMember::default()
        }))),
    ])
    .await;
    assert!(has_sidebar(&seen));
    let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, UnreadMode::AllPosts).unwrap();
    let c1 = sections[0].channels.iter().find(|c| c.id == "c1").unwrap();
    assert_eq!(c1.display_name, "Renamed");
    assert!(c1.muted);

    let (_, store, _dir) = run(vec![event(WsEvent::ChannelDeleted {
        channel_id: "c1".into(),
        delete_at: 50,
    })])
    .await;
    let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, UnreadMode::AllPosts).unwrap();
    assert!(sections[0].channels.iter().all(|c| c.id != "c1"));
    assert!(
        posts::post(store.conn(), "r1").unwrap().is_some(),
        "posts stay"
    );

    let (seen, store, _dir) = run(vec![
        // Someone else leaving changes nothing; the user leaving removes it.
        event(WsEvent::UserRemoved {
            user_id: "u2".into(),
            channel_id: "dm".into(),
            remover_id: "u2".into(),
        }),
        event(WsEvent::UserRemoved {
            user_id: ME.into(),
            channel_id: "c1".into(),
            remover_id: ME.into(),
        }),
    ])
    .await;
    assert!(sidebar::channel(store.conn(), "c1").unwrap().is_none());
    assert!(sidebar::channel(store.conn(), "dm").unwrap().is_some());
    let removed = |seen: &[ChangeSet]| {
        seen.iter()
            .any(|c| matches!(c, ChangeSet::RemovedFromChannel { .. }))
    };
    assert!(!removed(&seen), "leaving yourself is no news");
    assert!(
        seen.iter().any(|c| matches!(
            c,
            ChangeSet::LeftChannel { channel_id } if channel_id == "c1"
        )),
        "but a window showing it moves on"
    );

    // Removed by someone else: the app hears the channel's name and who.
    let (seen, _, _dir) = run(vec![event(WsEvent::UserRemoved {
        user_id: ME.into(),
        channel_id: "c1".into(),
        remover_id: "u2".into(),
    })])
    .await;
    assert!(seen.iter().any(|c| matches!(
        c,
        ChangeSet::RemovedFromChannel { channel_id, name, remover_id }
            if channel_id == "c1" && name == "c1" && remover_id == "u2"
    )));
}

#[tokio::test]
async fn users_statuses_and_preferences() {
    let (seen, store, _dir) = run(vec![
        event(WsEvent::UserUpdated(Box::new(User {
            id: "u2".into(),
            username: "ada.l".into(),
            last_picture_update: 42,
            ..User::default()
        }))),
        event(WsEvent::StatusChange {
            user_id: "u2".into(),
            status: "away".into(),
        }),
        event(WsEvent::PreferencesChanged(vec![Preference {
            user_id: ME.into(),
            category: "favorite_channel".into(),
            name: "c1".into(),
            value: "true".into(),
        }])),
    ])
    .await;
    let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, UnreadMode::AllPosts).unwrap();
    let dm = sections[0].channels.iter().find(|c| c.id == "dm").unwrap();
    assert_eq!(dm.display_name, "ada.l");
    assert!(
        seen.iter()
            .any(|c| matches!(c, ChangeSet::Presence(s) if s[0].status == "away"))
    );
    assert!(
        seen.iter()
            .any(|c| matches!(c, ChangeSet::AccountPreferences(_)))
    );
    // The app hears the new picture time, to fetch the new avatar (#153).
    assert!(seen.iter().any(|c| matches!(
        c,
        ChangeSet::Users(users) if users[0].id == "u2" && users[0].last_picture_update == 42
    )));
    assert_eq!(
        sidebar::preference(store.conn(), "favorite_channel", "c1")
            .unwrap()
            .as_deref(),
        Some("true")
    );
}

/// The sidebars go again only for someone in them, not for each status set
/// on a busy server.
#[tokio::test]
async fn a_user_update_sends_the_sidebars_they_are_in() {
    let sidebars = async |id: &str| {
        let user = User {
            id: id.into(),
            username: "ada".into(),
            nickname: "Countess".into(),
            ..User::default()
        };
        let (seen, ..) = run(vec![event(WsEvent::UserUpdated(Box::new(user)))]).await;
        assert!(seen.iter().any(|c| matches!(c, ChangeSet::Users(_))));
        seen.iter()
            .filter(|c| matches!(c, ChangeSet::Sidebar { .. }))
            .count()
    };
    assert_eq!(sidebars("u2").await, 1, "a direct message is with them");
    assert_eq!(sidebars("u3").await, 0, "nothing in the sidebar is theirs");
}

#[tokio::test]
async fn teams_and_categories() {
    let (seen, store, _dir) = run(vec![
        event(WsEvent::SidebarCategoryUpdated(vec![SidebarCategory {
            id: "cat".into(),
            team_id: "t1".into(),
            kind: "channels".into(),
            display_name: "Renamed".into(),
            channel_ids: vec!["dm".into(), "c1".into()],
            ..SidebarCategory::default()
        }])),
        event(WsEvent::UpdateTeam(Box::new(Team {
            id: "t1".into(),
            name: "one".into(),
            display_name: "First".into(),
            ..Team::default()
        }))),
    ])
    .await;
    let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, UnreadMode::AllPosts).unwrap();
    assert_eq!(sections[0].display_name, "Renamed");
    assert_eq!(sections[0].channels[0].id, "dm");
    let rail = seen
        .iter()
        .find_map(|c| match c {
            ChangeSet::Unreads { teams } => Some(teams.clone()),
            _ => None,
        })
        .unwrap();
    assert_eq!(rail[0].display_name, "First");

    let (_, store, _dir) = run(vec![event(WsEvent::LeaveTeam {
        team_id: "t1".into(),
        user_id: ME.into(),
    })])
    .await;
    assert!(
        sidebar::teams_with_unreads(store.conn(), ME, UnreadMode::AllPosts)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test]
async fn threads_and_drafts() {
    let draft = Draft {
        channel_id: "c1".into(),
        message: "half".into(),
        update_at: 5,
        ..Draft::default()
    };
    let (seen, store, _dir) = run(vec![
        Command::OpenThreadList {
            team_id: "t1".into(),
        },
        thread_updated("r1", "c1", 1, 0),
        event(WsEvent::ThreadReadChanged(ThreadReadChanged {
            thread_id: "r1".into(),
            timestamp: 40,
            ..ThreadReadChanged::default()
        })),
        event(WsEvent::DraftCreated(draft.clone())),
    ])
    .await;
    let list = all!(seen, ChangeSet::ThreadList { threads, .. } => threads.clone())
        .pop()
        .unwrap();
    assert_eq!((list[0].id.as_str(), list[0].unread_replies), ("r1", 0));
    assert!(
        seen.iter()
            .any(|c| matches!(c, ChangeSet::Draft { draft: Some(d), .. } if d.message == "half"))
    );
    assert_eq!(
        posts::draft(store.conn(), "c1", "")
            .unwrap()
            .unwrap()
            .message,
        "half"
    );

    let (seen, store, _dir) = run(vec![event(WsEvent::DraftDeleted(draft))]).await;
    assert!(
        seen.iter()
            .any(|c| matches!(c, ChangeSet::Draft { draft: None, .. }))
    );
    assert!(posts::draft(store.conn(), "c1", "").unwrap().is_none());
}

/// The app hears of a message the user sent from another tab, to let go of
/// the draft it was; not of one a webhook or the server posted as them.
#[tokio::test]
async fn a_message_sent_elsewhere_is_told() {
    let mine = |id: &str| post(id, "c1", "", ME, 20);
    let mut webhook = mine("p3");
    webhook.props = serde_json::from_str(r#"{"from_webhook": "true"}"#).unwrap();
    let mut joined = mine("p4");
    joined.kind = "system_join_channel".into();
    let (seen, ..) = run(vec![
        posted(mine("p2"), &[]),
        posted(webhook, &[]),
        posted(joined, &[]),
        posted(post("p5", "c1", "", "u2", 20), &[]),
    ])
    .await;
    let sent = all!(seen, ChangeSet::SentElsewhere(post) => post.id.clone());
    assert_eq!(sent, ["p2"]);
}

/// Another client marking direct and group messages read sends one
/// `thread_read_changed` per conversation with no thread, only its channel
/// (`MarkAllDirectAndGroupMessagesViewed`). Failing: the threads keep their
/// unread mentions, so the dock badge keeps counting them.
#[tokio::test]
async fn a_channel_wide_thread_read_clears_its_threads() {
    let (seen, store, _dir) = run(vec![
        Command::OpenThreadList {
            team_id: "t1".into(),
        },
        thread_updated("d1", "dm", 1, 1),
        event(WsEvent::ThreadReadChanged(ThreadReadChanged {
            channel_id: "dm".into(),
            timestamp: 40,
            ..ThreadReadChanged::default()
        })),
    ])
    .await;
    let list = all!(seen, ChangeSet::ThreadList { threads, .. } => threads.clone())
        .pop()
        .unwrap();
    assert_eq!(
        (
            list[0].id.as_str(),
            list[0].unread_replies,
            list[0].unread_mentions
        ),
        ("d1", 0, 0),
        "the list the badge counts"
    );
    let stored = posts::threads(store.conn(), "t1", true, 10).unwrap();
    assert!(stored.is_empty(), "still unread: {stored:?}");
}

/// "Mark all as read" in another client's Threads view names only the
/// team (`UpdateThreadsReadForUser`), and no time.
#[tokio::test]
async fn a_team_wide_thread_read_clears_the_teams_threads() {
    let (_, store, _dir) = run(vec![
        thread_updated("r1", "c1", 1, 1),
        event(WsEvent::ThreadReadChanged(ThreadReadChanged {
            team_id: "t1".into(),
            ..ThreadReadChanged::default()
        })),
    ])
    .await;
    assert!(
        posts::threads(store.conn(), "t1", true, 10)
            .unwrap()
            .is_empty()
    );
}

/// In a muted channel where the user takes `@channel`, `@all` and `@here`,
/// the sidebar and the rail say which mentions only those made, so the
/// app icon can leave them out; naming the user still counts.
#[tokio::test]
async fn channel_wide_mentions_in_a_muted_channel_are_told_apart() {
    let me = User {
        id: ME.into(),
        username: "arya".into(),
        notify_props: HashMap::from([("channel".to_owned(), "true".to_owned())]),
        ..User::default()
    };
    let muted = ChannelMember {
        channel_id: "c1".into(),
        user_id: ME.into(),
        msg_count: 2,
        msg_count_root: 2,
        notify_props: HashMap::from([
            ("mark_unread".to_owned(), "mention".to_owned()),
            ("ignore_channel_mentions".to_owned(), "off".to_owned()),
        ]),
        ..ChannelMember::default()
    };
    let mut wide = post("p2", "c1", "", "u2", 20);
    wide.message = "@here standup".into();
    let mut named = post("p3", "c1", "", "u2", 21);
    named.message = "@arya can you look".into();
    let (seen, _, _dir) = run(vec![
        event(WsEvent::UserUpdated(Box::new(me))),
        event(WsEvent::ChannelMemberUpdated(Box::new(muted))),
        posted(wide, &[ME]),
        posted(named, &[ME]),
    ])
    .await;
    let row = seen
        .iter()
        .rev()
        .find_map(|c| match c {
            ChangeSet::Sidebar { team_id, sections } if team_id == "t1" => sections[0]
                .channels
                .iter()
                .find(|channel| channel.id == "c1")
                .cloned(),
            _ => None,
        })
        .unwrap();
    assert_eq!((row.unreads.mentions, row.unreads.wide_mentions), (2, 1));
    let team = seen
        .iter()
        .rev()
        .find_map(|c| match c {
            ChangeSet::Unreads { teams } => teams.iter().find(|t| t.id == "t1").cloned(),
            _ => None,
        })
        .unwrap();
    assert_eq!((team.mentions, team.wide_mentions), (2, 1));
}

#[tokio::test]
async fn a_root_edit_reaches_the_threads_list() {
    let (seen, _, _dir) = run(vec![
        Command::OpenThreadList {
            team_id: "t1".into(),
        },
        thread_updated("r1", "c1", 0, 0),
        event(WsEvent::PostEdited(Box::new(Post {
            message: "reworded".into(),
            edit_at: 20,
            ..post("r1", "c1", "", "u2", 10)
        }))),
    ])
    .await;
    let roots = all!(seen, ChangeSet::ThreadList { roots, .. } => roots.clone())
        .pop()
        .unwrap();
    assert_eq!(roots[0].message, "reworded");

    // Deleted, the thread leaves the list.
    let (seen, _, _dir) = run(vec![
        Command::OpenThreadList {
            team_id: "t1".into(),
        },
        thread_updated("r1", "c1", 0, 0),
        event(WsEvent::PostDeleted(Box::new(Post {
            delete_at: 40,
            ..post("r1", "c1", "", "u2", 10)
        }))),
    ])
    .await;
    let threads = all!(seen, ChangeSet::ThreadList { threads, .. } => threads.clone())
        .pop()
        .unwrap();
    assert!(threads.is_empty(), "{threads:?}");
}

#[tokio::test]
async fn open_threads_get_their_replies() {
    let (seen, _, _dir) = run(vec![
        Command::OpenThread {
            root_id: "r1".into(),
        },
        posted(post("reply", "c1", "r1", "u2", 30), &[]),
    ])
    .await;
    let thread = all!(seen, ChangeSet::Thread { posts, .. } => posts.clone())
        .pop()
        .unwrap();
    let ids: Vec<&str> = thread.iter().map(|p| p.id.as_str()).collect();
    assert_eq!(ids, ["r1", "reply"]);
}

#[tokio::test]
async fn ephemeral_and_typing_are_not_stored() {
    let (seen, store, _dir) = run(vec![
        event(WsEvent::EphemeralMessage(Box::new(post(
            "eph", "c1", "", "system", 50,
        )))),
        event(WsEvent::Typing {
            user_id: "u2".into(),
            channel_id: "c1".into(),
            parent_id: String::new(),
        }),
    ])
    .await;
    assert!(
        seen.iter()
            .any(|c| matches!(c, ChangeSet::Ephemeral(p) if p.id == "eph"))
    );
    assert!(seen.iter().any(|c| matches!(c, ChangeSet::Typing { .. })));
    assert!(posts::post(store.conn(), "eph").unwrap().is_none());
}

/// #211: an integration changes or removes its ephemeral post with the
/// usual post events; those go to the view and stay out of the store too.
#[tokio::test]
async fn ephemeral_edits_and_deletes_are_not_stored() {
    let ephemeral = |at: i64, deleted: i64| {
        let mut post = post("eph", "c1", "", "bot", 50);
        post.kind = "system_ephemeral".into();
        post.update_at = at;
        post.delete_at = deleted;
        Box::new(post)
    };
    let (seen, store, _dir) = run(vec![
        event(WsEvent::EphemeralMessage(ephemeral(50, 0))),
        event(WsEvent::PostEdited(ephemeral(60, 0))),
        event(WsEvent::PostDeleted(ephemeral(70, 70))),
    ])
    .await;
    let shown = all!(seen, ChangeSet::Ephemeral(p) => (p.update_at, p.delete_at));
    assert_eq!(shown, [(50, 0), (60, 0), (70, 70)]);
    assert!(posts::post(store.conn(), "eph").unwrap().is_none());
}

/// #211: an integration's dialog goes to the view as it came.
#[tokio::test]
async fn an_open_dialog_reaches_the_view() {
    let open = matty_api::models::OpenDialogRequest {
        trigger_id: String::new(),
        url: "https://hook.example.com".into(),
        dialog: matty_api::models::Dialog {
            callback_id: "deploy".into(),
            title: "Approve".into(),
            ..Default::default()
        },
    };
    let (seen, _store, _dir) = run(vec![event(WsEvent::OpenDialog(Box::new(open.clone())))]).await;
    assert!(
        seen.iter()
            .any(|c| matches!(c, ChangeSet::OpenDialog(d) if **d == open))
    );
}

/// A plugin's words go to the view, unless it has none.
#[tokio::test]
async fn a_plugins_notice_reaches_the_view() {
    let said = |words: &str| PluginNotice::Said(words.into());
    let (seen, _store, _dir) = run(vec![
        event(WsEvent::PluginNotice(said(" "))),
        event(WsEvent::PluginNotice(said("The export is ready."))),
    ])
    .await;
    let shown = all!(seen, ChangeSet::PluginNotice(notice) => notice.clone());
    assert_eq!(shown, [said("The export is ready.")]);
}

mod fetches {
    use super::*;
    use crate::common;
    use matty_sync::Connection;
    use serde_json::json;

    use wiremock::MockServer;

    /// A server with channel `new` in t9, a team the account does not list.
    async fn server() -> MockServer {
        let server = common::server().await;
        on(&server, "GET", "users/me/teams/t9/channels/categories")
            .answer(json!({"categories": [{
                "id": "t9-channels", "team_id": "t9", "type": "channels",
                "display_name": "Channels", "channel_ids": ["new"]
            }], "order": ["t9-channels"]}))
            .await;
        on(&server, "GET", "channels/new")
            .once(json!({
                "id": "new", "team_id": "t9", "type": "O", "name": "new",
                "display_name": "New", "total_msg_count": 1, "total_msg_count_root": 1
            }))
            .await;
        on(&server, "GET", "channels/new/members/me")
            .once(json!({
                "channel_id": "new", "user_id": ME, "msg_count": 0, "msg_count_root": 0,
                "mention_count": 0, "notify_props": {"mark_unread": "all"}
            }))
            .await;
        server
    }

    /// The server counts a mention and only then sends the post. A
    /// membership fetched in between has the mention, and the event adds it
    /// again: being added to a channel showed two mentions for the one
    /// message. The engine cannot tell, so it asks the server, once.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_mention_the_membership_may_hold_is_asked_for_again() {
        let server = common::server().await;
        let member = |mentions: i64, at: i64| {
            json!({
                "channel_id": "c1", "user_id": ME, "msg_count": 0, "msg_count_root": 0,
                "mention_count": mentions, "mention_count_root": mentions,
                "last_update_at": at, "notify_props": {"mark_unread": "all"}
            })
        };
        // The server's answer: one mention, which it counted at 25.
        on(&server, "GET", "channels/c1/members/me")
            .once(member(1, 25))
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let mentions = || {
            let store = Store::open(&path).unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME).unwrap();
            member.map(|member| member.mention_count)
        };
        // The membership as fetched after the server counted the mention.
        let fetched = serde_json::from_value(member(1, 25)).unwrap();
        sync.send(event(WsEvent::ChannelMemberUpdated(Box::new(fetched))));
        // Posted at 20, before that: its mention may be the one it has.
        sync.send(posted(post("p2", "c1", "", "u2", 20), &[ME]));
        let mut asked = false;
        for _ in 0..100 {
            asked = server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .any(|request| request.url.path().ends_with("channels/c1/members/me"));
            if asked && mentions() == Some(1) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(asked, "the membership was not asked for");
        assert_eq!(mentions(), Some(1), "the server's count");
        // Posted after the server's last change: a new mention, counted
        // here without asking (the answer above is given only once).
        sync.send(posted(post("p3", "c1", "", "u2", 30), &[ME]));
        for _ in 0..100 {
            if mentions() == Some(2) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(mentions(), Some(2));
        drop(sync);
        server.verify().await;
    }

    /// The server makes a post, and sends its event only after counting it
    /// for everyone. A view in between reads the post, and the view's event
    /// can come first: the post then showed as unread until the next load.
    /// The view's event does not say which posts it read, so the engine
    /// asks for the membership, once, when a post follows a view.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_post_right_after_a_view_asks_what_the_view_read() {
        let server = common::server().await;
        // The server's answer: the view read the channel's one message.
        on(&server, "GET", "channels/c1/members/me")
            .once(json!({
                "channel_id": "c1", "user_id": ME, "msg_count": 1, "msg_count_root": 1,
                "mention_count": 0, "mention_count_root": 0, "last_viewed_at": 20,
                "last_update_at": 20, "notify_props": {"mark_unread": "all"}
            }))
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let unread = || {
            let store = Store::open(&path).unwrap();
            let channel = sidebar::channel(store.conn(), "c1").unwrap().unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME).unwrap();
            member.map(|member| channel.total_msg_count - member.msg_count)
        };
        // The view's event carries the newest post's time from before the
        // view, and p2 was posted in between.
        sync.send(event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 10)]),
        }));
        sync.send(posted(post("p2", "c1", "", "u2", 20), &[]));
        let mut asked = false;
        for _ in 0..100 {
            asked = server
                .received_requests()
                .await
                .unwrap()
                .iter()
                .any(|request| request.url.path().ends_with("channels/c1/members/me"));
            if asked && unread() == Some(0) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert!(asked, "the membership was not asked for");
        assert_eq!(unread(), Some(0), "the view read it");
        // The next post is new, and nothing is asked (the answer above is
        // given only once).
        sync.send(posted(post("p3", "c1", "", "u2", 30), &[]));
        for _ in 0..100 {
            if unread() == Some(1) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(unread(), Some(1));
        drop(sync);
        server.verify().await;
    }

    /// The answer to that question can be from before the channel was read
    /// again. The view since means it settles nothing, so the mention it
    /// still holds does not come back: the server is asked again.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_from_before_a_second_view_brings_no_mention_back() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = common::server().await;
        let member = |read: i64, mentions: i64, at: i64| {
            json!({
                "channel_id": "c1", "user_id": ME, "msg_count": read, "msg_count_root": read,
                "mention_count": mentions, "mention_count_root": mentions,
                "last_viewed_at": at, "last_update_at": at,
                "notify_props": {"mark_unread": "all"}
            })
        };
        // The first answer is slow and from before what follows here; asked
        // again, the server says how it is now.
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        on(&server, "GET", "channels/c1/members/me")
            .answer(move |_: &wiremock::Request| {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(member(1, 1, 22))
                        .set_delay(Duration::from_millis(400))
                } else {
                    wiremock::ResponseTemplate::new(200).set_body_json(member(1, 0, 20))
                }
            })
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let state = || {
            let store = Store::open(&path).unwrap();
            let channel = sidebar::channel(store.conn(), "c1").unwrap().unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME)
                .unwrap()
                .unwrap();
            (
                channel.total_msg_count - member.msg_count,
                member.mention_count,
            )
        };
        sync.send(event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 10)]),
        }));
        sync.send(posted(post("p2", "c1", "", "u2", 20), &[ME]));
        tokio::time::sleep(Duration::from_millis(100)).await;
        // Read again, here or elsewhere, before the answer arrives.
        sync.send(event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 20)]),
        }));
        tokio::time::sleep(Duration::from_millis(1600)).await;
        assert_eq!(state(), (0, 0), "(unread messages, mentions)");
        assert_eq!(asked.load(Ordering::Relaxed), 2, "asked again, once");
        drop(sync);
    }

    /// Nor does the answer take a mention away: the server may have read
    /// the membership before it counted a mention whose post is here
    /// already. A mention counted since the question means asking again.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_about_a_view_loses_no_mention_counted_since() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = common::server().await;
        let member = |read: i64, mentions: i64, at: i64| {
            json!({
                "channel_id": "c1", "user_id": ME, "msg_count": read, "msg_count_root": read,
                "mention_count": mentions, "mention_count_root": mentions,
                "last_viewed_at": at, "last_update_at": at,
                "notify_props": {"mark_unread": "all"}
            })
        };
        // The first answer is slow and from before what follows here; asked
        // again, the server says how it is now.
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        on(&server, "GET", "channels/c1/members/me")
            .answer(move |_: &wiremock::Request| {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(member(1, 1, 25))
                        .set_delay(Duration::from_millis(400))
                } else {
                    wiremock::ResponseTemplate::new(200).set_body_json(member(1, 2, 27))
                }
            })
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let mentions = || {
            let store = Store::open(&path).unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME).unwrap();
            member.map(|member| member.mention_count)
        };
        sync.send(event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 10)]),
        }));
        sync.send(posted(post("p2", "c1", "", "u2", 21), &[ME]));
        sync.send(posted(post("p3", "c1", "", "u3", 22), &[ME]));
        tokio::time::sleep(Duration::from_millis(1600)).await;
        assert_eq!(mentions(), Some(2), "two posts mention the user");
        assert_eq!(asked.load(Ordering::Relaxed), 2, "asked again, once");
        drop(sync);
    }

    /// A post marked unread while that answer is on its way stays unread:
    /// the answer is from before the mark, so the server is asked again.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_about_a_view_does_not_undo_a_mark_unread() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = common::server().await;
        let member = |read: i64, mentions: i64, at: i64| {
            json!({
                "channel_id": "c1", "user_id": ME, "msg_count": read, "msg_count_root": read,
                "mention_count": mentions, "mention_count_root": mentions,
                "last_viewed_at": at, "last_update_at": at,
                "notify_props": {"mark_unread": "all"}
            })
        };
        // The first answer is slow and from before what follows here; asked
        // again, the server says how it is now.
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        on(&server, "GET", "channels/c1/members/me")
            .answer(move |_: &wiremock::Request| {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(member(1, 0, 20))
                        .set_delay(Duration::from_millis(400))
                } else {
                    wiremock::ResponseTemplate::new(200).set_body_json(member(0, 0, 19))
                }
            })
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let unread = || {
            let store = Store::open(&path).unwrap();
            let channel = sidebar::channel(store.conn(), "c1").unwrap().unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME)
                .unwrap()
                .unwrap();
            channel.total_msg_count - member.msg_count
        };
        sync.send(event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 10)]),
        }));
        sync.send(posted(post("p2", "c1", "", "u2", 20), &[]));
        tokio::time::sleep(Duration::from_millis(100)).await;
        sync.send(event(WsEvent::PostUnread {
            channel_id: "c1".into(),
            unread: ChannelUnreadAt {
                channel_id: "c1".into(),
                user_id: ME.into(),
                msg_count: 0,
                msg_count_root: 0,
                last_viewed_at: 19,
                ..ChannelUnreadAt::default()
            },
        }));
        tokio::time::sleep(Duration::from_millis(1300)).await;
        assert_eq!(unread(), 1, "p2 was marked unread");
        assert_eq!(asked.load(Ordering::Relaxed), 2, "asked again, once");
        drop(sync);
    }

    /// The server may read the membership before it counts a mention whose
    /// post is here by the time the answer is. That answer would take the
    /// mention away, and nothing about it says so: a mention counted while
    /// an answer was on its way means asking again.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_a_mention_overtook_is_asked_for_again() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = common::server().await;
        let member = |mentions: i64, at: i64| {
            json!({
                "channel_id": "c1", "user_id": ME, "msg_count": 0, "msg_count_root": 0,
                "mention_count": mentions, "mention_count_root": mentions,
                "last_update_at": at, "notify_props": {"mark_unread": "all"}
            })
        };
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        on(&server, "GET", "channels/c1/members/me")
            .answer(move |_: &wiremock::Request| {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    // Read after p2 and p3 were counted (at 25), before p4
                    // (made at 23, counted at 27).
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(member(2, 25))
                        .set_delay(Duration::from_millis(400))
                } else {
                    wiremock::ResponseTemplate::new(200).set_body_json(member(3, 27))
                }
            })
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let mentions = || {
            let store = Store::open(&path).unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME).unwrap();
            member.map(|member| member.mention_count)
        };
        sync.send(posted(post("p2", "c1", "", "u2", 22), &[ME]));
        sync.send(posted(post("p3", "c1", "", "u3", 21), &[ME]));
        sync.send(posted(post("p4", "c1", "", "u4", 23), &[ME]));
        tokio::time::sleep(Duration::from_millis(1600)).await;
        assert_eq!(mentions(), Some(3), "three posts mention the user");
        assert_eq!(asked.load(Ordering::Relaxed), 2, "asked again, once");
        drop(sync);
    }

    /// A question the server did not answer must not keep the next one from
    /// being asked.
    #[tokio::test(flavor = "multi_thread")]
    async fn a_question_that_failed_does_not_block_the_next() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = common::server().await;
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        on(&server, "GET", "channels/c1/members/me")
            .answer(move |_: &wiremock::Request| {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    wiremock::ResponseTemplate::new(500)
                } else {
                    // Both views read everything: two messages.
                    wiremock::ResponseTemplate::new(200).set_body_json(json!({
                        "channel_id": "c1", "user_id": ME, "msg_count": 2, "msg_count_root": 2,
                        "mention_count": 0, "mention_count_root": 0, "last_viewed_at": 30,
                        "last_update_at": 30, "notify_props": {"mark_unread": "all"}
                    }))
                }
            })
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let unread = || {
            let store = Store::open(&path).unwrap();
            let channel = sidebar::channel(store.conn(), "c1").unwrap().unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME)
                .unwrap()
                .unwrap();
            channel.total_msg_count - member.msg_count
        };
        sync.send(event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 10)]),
        }));
        sync.send(posted(post("p2", "c1", "", "u2", 20), &[]));
        tokio::time::sleep(Duration::from_millis(1500)).await;
        sync.send(event(WsEvent::MultipleChannelsViewed {
            channel_times: HashMap::from([("c1".to_owned(), 20)]),
        }));
        sync.send(posted(post("p3", "c1", "", "u2", 30), &[]));
        for _ in 0..60 {
            if asked.load(Ordering::Relaxed) == 2 && unread() == 0 {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(
            asked.load(Ordering::Relaxed),
            2,
            "asked again after the failure"
        );
        assert_eq!(unread(), 0, "the second view read p3");
        drop(sync);
    }

    /// The answer can be from before a later mention: the server read the
    /// membership, another mention came and was counted here, and only then
    /// did the answer arrive. It must not take the later mention back, nor
    /// leave the doubled one: the membership is asked for once more.
    #[tokio::test(flavor = "multi_thread")]
    async fn an_answer_from_before_a_later_mention_is_asked_for_again() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        let server = common::server().await;
        let member = |mentions: i64, at: i64| {
            json!({
                "channel_id": "c1", "user_id": ME, "msg_count": 0, "msg_count_root": 0,
                "mention_count": mentions, "mention_count_root": mentions,
                "last_update_at": at, "notify_props": {"mark_unread": "all"}
            })
        };
        // The first answer is slow and from before the second mention; the
        // server has counted both by the time it is asked again.
        let asked = std::sync::Arc::new(AtomicUsize::new(0));
        let count = asked.clone();
        on(&server, "GET", "channels/c1/members/me")
            .answer(move |_: &wiremock::Request| {
                if count.fetch_add(1, Ordering::Relaxed) == 0 {
                    wiremock::ResponseTemplate::new(200)
                        .set_body_json(member(1, 25))
                        .set_delay(Duration::from_millis(400))
                } else {
                    wiremock::ResponseTemplate::new(200).set_body_json(member(2, 31))
                }
            })
            .await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));
        let fetched = serde_json::from_value(member(1, 25)).unwrap();
        sync.send(event(WsEvent::ChannelMemberUpdated(Box::new(fetched))));
        sync.send(posted(post("p2", "c1", "", "u2", 20), &[ME]));
        sync.send(posted(post("p3", "c1", "", "u2", 30), &[ME]));
        let mentions = || {
            let store = Store::open(&path).unwrap();
            let member = sidebar::channel_member(store.conn(), "c1", ME).unwrap();
            member.map(|member| member.mention_count)
        };
        for _ in 0..100 {
            if asked.load(Ordering::Relaxed) >= 2 && mentions() == Some(2) {
                break;
            }
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(mentions(), Some(2), "two posts mention the user");
        assert_eq!(asked.load(Ordering::Relaxed), 2);
        drop(sync);
    }

    #[tokio::test(flavor = "multi_thread")]
    async fn a_post_in_an_unknown_channel_fetches_it() {
        let server = server().await;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("account.sqlite");
        let (sync, changes) = spawned_over(Store::open(&path).unwrap(), &server);
        wait_for!(changes, ChangeSet::Connection(Connection::Loaded));

        sync.send(posted(post("p1", "new", "", "u2", 5), &[]));
        // The channel arrives, then its categories, then the sidebar.
        wait_for!(
            changes, ChangeSet::Sidebar { team_id, sections }
                if team_id == "t9" && sections.first().is_some_and(|s| !s.channels.is_empty())
        );
        drop(sync);
        tokio::time::sleep(Duration::from_millis(100)).await;
        let store = Store::open(&path).unwrap();
        let channel = sidebar::channel(store.conn(), "new").unwrap().unwrap();
        assert_eq!(channel.display_name, "New");
        assert!(posts::post(store.conn(), "p1").unwrap().is_some());
        server.verify().await;
    }
}

#[tokio::test]
async fn acknowledgement_events_keep_the_post_current() {
    use matty_api::models::PostAcknowledgement;
    let ack = |user: &str| PostAcknowledgement {
        user_id: user.into(),
        post_id: "r1".into(),
        acknowledged_at: 50,
    };
    let (seen, store, _dir) = run(vec![
        open("c1"),
        event(WsEvent::PostAcknowledgementAdded(ack("u2"))),
        event(WsEvent::PostAcknowledgementAdded(ack(ME))),
        event(WsEvent::PostAcknowledgementRemoved(ack("u2"))),
    ])
    .await;
    let stored = posts::post(store.conn(), "r1").unwrap().unwrap();
    assert_eq!(stored.metadata.acknowledgements, vec![ack(ME)]);
    let shown = seen.iter().rev().find_map(|c| match c {
        ChangeSet::Posts { posts, .. } => posts.iter().find(|p| p.id == "r1").cloned(),
        _ => None,
    });
    assert_eq!(shown.unwrap().metadata.acknowledgements, vec![ack(ME)]);
}

#[tokio::test]
async fn an_urgent_mention_counts_as_urgent() {
    use matty_api::models::PostPriority;
    let mut urgent = post("p2", "c1", "", "u2", 20);
    urgent.metadata.priority = Some(PostPriority {
        priority: PostPriority::URGENT.into(),
        ..PostPriority::default()
    });
    let mut unmentioned = post("p3", "c1", "", "u2", 30);
    unmentioned.metadata.priority = urgent.metadata.priority.clone();
    let (_, store, _dir) = run(vec![posted(urgent, &[ME]), posted(unmentioned, &[])]).await;
    let sections = sidebar::sidebar_snapshot(store.conn(), "t1", ME, UnreadMode::AllPosts).unwrap();
    let row = sections[0].channels.iter().find(|c| c.id == "c1").unwrap();
    assert_eq!(row.unreads.urgent_mentions, 1);
}

#[tokio::test]
async fn scheduled_post_events_publish_the_list() {
    use matty_api::models::ScheduledPost;
    let scheduled = |id: &str, at: i64, message: &str| ScheduledPost {
        id: id.into(),
        channel_id: "c1".into(),
        message: message.into(),
        scheduled_at: at,
        ..ScheduledPost::default()
    };
    let (seen, _, _dir) = run(vec![
        event(WsEvent::ScheduledPostCreated(scheduled("s1", 200, "later"))),
        event(WsEvent::ScheduledPostCreated(scheduled(
            "s2", 100, "sooner",
        ))),
        event(WsEvent::ScheduledPostUpdated(scheduled(
            "s1",
            300,
            "much later",
        ))),
        event(WsEvent::ScheduledPostDeleted(scheduled("s2", 100, ""))),
    ])
    .await;
    let last = all!(seen, ChangeSet::Scheduled(posts) => posts.clone())
        .pop()
        .unwrap();
    assert_eq!(last.len(), 1);
    assert_eq!(
        (last[0].id.as_str(), last[0].message.as_str()),
        ("s1", "much later")
    );
}

#[tokio::test]
async fn an_added_emoji_is_published_at_once() {
    let emoji = matty_api::models::Emoji {
        id: "e1".into(),
        name: "shipit".into(),
        creator_id: "u2".into(),
        update_at: 5,
        ..Default::default()
    };
    let (seen, _store, _dir) = run(vec![event(WsEvent::EmojiAdded(emoji))]).await;
    assert!(seen.iter().any(|change| matches!(
        change,
        ChangeSet::CustomEmoji(emoji) if emoji.iter().any(|one| one.name == "shipit")
    )));
}

/// An old message the cache does not hold is edited or pinned: nothing new
/// was written, so the channel stays as read as it was.
#[tokio::test]
async fn an_edit_of_an_old_uncached_post_is_not_unread() {
    let pinned = Post {
        is_pinned: true,
        update_at: 30,
        ..post("old", "c1", "", "u2", 5)
    };
    let (_, store, _dir) = run(vec![
        posted(post("p2", "c1", "", "u2", 20), &[]),
        event(WsEvent::PostEdited(Box::new(pinned))),
    ])
    .await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (1, 0));
    assert!(posts::post(store.conn(), "old").unwrap().is_none());
}

/// The answer to the user's own delete and the server's event for it are one
/// delete.
#[tokio::test]
async fn a_reply_deleted_twice_counts_once() {
    let deleted = event(WsEvent::PostDeleted(Box::new(Post {
        delete_at: 40,
        ..post("a1", "c1", "r1", "u2", 20)
    })));
    let (_, store, _dir) = run(vec![
        posted(post("a1", "c1", "r1", "u2", 20), &[]),
        posted(post("a2", "c1", "r1", "u2", 30), &[]),
        deleted.clone(),
        deleted,
    ])
    .await;
    let root = posts::post(store.conn(), "r1").unwrap().unwrap();
    assert_eq!(root.reply_count, 1);
}

/// The server says nothing of a thread whose last reply was deleted, which
/// stayed unread.
#[tokio::test]
async fn a_thread_is_not_unread_for_a_deleted_reply() {
    let deleted = event(WsEvent::PostDeleted(Box::new(Post {
        delete_at: 40,
        ..post("a1", "c1", "r1", "u2", 30)
    })));
    let (seen, store, _dir) = run(vec![
        posted(post("a1", "c1", "r1", "u2", 30), &[ME]),
        thread_updated("r1", "c1", 1, 1),
        Command::OpenThreadList {
            team_id: "t1".into(),
        },
        deleted.clone(),
        deleted,
    ])
    .await;
    let thread = &posts::threads(store.conn(), "t1", false, 9).unwrap()[0];
    let left = (thread.unread_replies, thread.unread_mentions);
    assert_eq!((thread.reply_count, left), (0, (0, 0)));
    let list = all!(seen, ChangeSet::ThreadList { threads, .. } => threads.clone());
    assert_eq!(
        list.last().unwrap()[0].unread_replies,
        0,
        "the list shows it"
    );
}

/// A new channel whose membership does not load is asked for again with its
/// next message, rather than kept without a place in the sidebar.
#[tokio::test(flavor = "multi_thread")]
async fn a_new_channel_whose_membership_failed_is_asked_for_again() {
    use crate::common::{connected, request, server, times_asked, until};

    let server = server().await;
    let (sync, _changes) = connected(&server).await;
    on(&server, "GET", "channels/c9")
        .answer(serde_json::json!({"id": "c9", "team_id": "t1", "type": "O", "name": "c9"}))
        .await;
    request("GET", "channels/c9/members/me")
        .respond_with(wiremock::ResponseTemplate::new(500))
        .mount(&server)
        .await;
    for (count, id) in [(1, "n1"), (2, "n2")] {
        sync.send(posted(post(id, "c9", "", "u2", count), &[]));
        let asked = async || times_asked(&server, "/c9/members/me").await >= count as usize;
        assert!(until(asked).await, "asked fewer than {count} times");
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
}

/// The server's word on `c1`.
fn channel_updated(total: i64, last: i64, update_at: i64) -> Command {
    event(WsEvent::ChannelUpdated(Box::new(Channel {
        id: "c1".into(),
        team_id: "t1".into(),
        kind: "O".into(),
        name: "c1".into(),
        display_name: "c1".into(),
        total_msg_count: total,
        total_msg_count_root: total,
        last_post_at: last,
        update_at,
        ..Channel::default()
    })))
}

/// What is unread in `c1`, and how many posts were told of.
fn told(seen: &[ChangeSet], store: &Store) -> ((i64, i64), usize) {
    (
        unreads(store, "c1", UnreadMode::AllPosts),
        seen.iter()
            .filter(|c| matches!(c, ChangeSet::Arrived(_)))
            .count(),
    )
}

/// A page brought r1, the user read the channel, then r1's event comes.
#[tokio::test]
async fn a_post_read_before_its_event_stays_read() {
    let view = Command::ViewChannel {
        channel_id: "c1".into(),
        prev_channel_id: String::new(),
    };
    let (seen, store, _d) = run(vec![view, posted(post("r1", "c1", "", "u2", 10), &[ME])]).await;
    assert_eq!(told(&seen, &store), ((0, 0), 0));
}

/// The same, with the server's own view event before the post's.
#[tokio::test]
async fn a_post_read_elsewhere_before_its_event_stays_read() {
    let view = event(WsEvent::MultipleChannelsViewed {
        channel_times: [("c1".to_owned(), 11)].into(),
    });
    let (seen, store, _d) = run(vec![view, posted(post("r1", "c1", "", "u2", 10), &[ME])]).await;
    assert_eq!(told(&seen, &store), ((0, 0), 0));
}

/// A catch-up brought r1 already deleted, then its event comes.
#[tokio::test]
async fn a_post_deleted_before_its_event_is_not_told_of() {
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path(), ME);
    let store = Store::open(&path).unwrap();
    posts::mark_deleted(store.conn(), "r1", 15).unwrap();
    let sync = matty_sync::spawn(store).unwrap();
    let changes = sync.subscribe();
    sync.send(posted(post("r1", "c1", "", "u2", 10), &[ME]));
    drop(sync);
    let mut seen = Vec::new();
    while let Ok(change) = changes.recv().await {
        seen.push(change);
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(told(&seen, &store).1, 0);
}

/// An answer older than the cached channel is not stored, but noted.
#[tokio::test]
async fn an_answer_that_is_not_stored_counts_no_post() {
    let (seen, store, _d) = run(vec![
        channel_updated(2, 10, 100),
        channel_updated(3, 20, 50),
        posted(post("p", "c1", "", "u2", 20), &[]),
    ])
    .await;
    assert_eq!(told(&seen, &store), ((1, 0), 1));
}

/// The channel's count has it all the same: one short, the next post would
/// look read.
#[tokio::test]
async fn a_post_read_before_its_event_hides_no_later_one() {
    let view = event(WsEvent::MultipleChannelsViewed {
        channel_times: [("c1".to_owned(), 11)].into(),
    });
    let r1 = || posted(post("r1", "c1", "", "u2", 10), &[]);
    let (_, store, _d) = run(vec![view, r1(), r1()]).await;
    let channel = sidebar::channel(store.conn(), "c1").unwrap().unwrap();
    let member = sidebar::channel_member(store.conn(), "c1", ME).unwrap();
    assert_eq!((channel.total_msg_count, member.unwrap().msg_count), (3, 3));
}

/// An answer that is not stored must not forget a post either.
#[tokio::test]
async fn an_answer_that_is_not_stored_forgets_no_post() {
    let (_, store, _d) = run(vec![
        channel_updated(2, 10, 100),
        posted(post("p", "c1", "", "u2", 30), &[]),
        channel_updated(4, 30, 50),
        channel_updated(3, 25, 100),
        posted(post("q", "c1", "", "u2", 25), &[]),
    ])
    .await;
    let got = unreads(&store, "c1", UnreadMode::AllPosts);
    assert_eq!(got, (2, 0));
}

/// The server tells of two posts made at once in any order. The older one,
/// which a page brought already, is not a duplicate for coming second.
#[tokio::test]
async fn a_loaded_post_counts_when_its_event_comes_after_a_newer_ones() {
    // The cache has `r1`, made at 10, and no count has it.
    let r1 = || posted(post("r1", "c1", "", "u2", 10), &[ME]);
    let q = || posted(post("q", "c1", "", "u2", 11), &[ME]);
    let (seen, store, _d) = run(vec![channel_updated(2, 5, 0), q(), r1(), r1(), q()]).await;
    assert_eq!(told(&seen, &store), ((2, 2), 2));
}

/// An event that comes again, long after its post was counted, counts
/// nothing, whatever times the posts since then have.
#[tokio::test]
async fn an_event_that_comes_again_counts_nothing() {
    let p = |id: &str, at: i64| posted(post(id, "c1", "", "u2", at), &[ME]);
    let mut events = vec![channel_updated(2, 5, 0), p("first", 101), p("old", 100)];
    events.extend((0..80).map(|i| p(&format!("n{i}"), 200 + i)));
    events.push(p("back-dated", 50));
    events.push(p("first", 101));
    events.extend((0..80).map(|i| p(&format!("n{i}"), 200 + i)));
    let (seen, store, _d) = run(events).await;
    assert_eq!(told(&seen, &store), ((83, 83), 83));
}

/// Nor after Matty started again, when the server's answer is an old one.
#[tokio::test]
async fn an_event_from_before_the_start_counts_nothing() {
    let p = |id: &str, at: i64| posted(post(id, "c1", "", "u2", at), &[ME]);
    let dir = tempfile::tempdir().unwrap();
    let path = cache(dir.path(), ME);
    let mut seen = Vec::new();
    for events in [vec![p("p", 20)], vec![p("q", 21), p("p", 20)]] {
        let sync = matty_sync::spawn(Store::open(&path).unwrap()).unwrap();
        let changes = sync.subscribe();
        sync.send(channel_updated(2, 5, 0));
        for event in events {
            sync.send(event);
        }
        drop(sync);
        while let Ok(change) = changes.recv().await {
            seen.push(change);
        }
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(told(&seen, &store), ((2, 2), 2));
}

/// The membership has both read (from a load), my own post's event is first.
#[tokio::test]
async fn my_post_outruns_one_read_elsewhere() {
    let member = event(WsEvent::ChannelMemberUpdated(Box::new(ChannelMember {
        channel_id: "c1".into(),
        user_id: ME.into(),
        msg_count: 3,
        msg_count_root: 3,
        last_viewed_at: 20,
        last_update_at: 20,
        ..ChannelMember::default()
    })));
    let (_, store, _dir) = run(vec![
        member,
        posted(post("mine", "c1", "", ME, 21), &[]),
        posted(post("p", "c1", "", "u2", 20), &[]),
    ])
    .await;
    assert_eq!(unreads(&store, "c1", UnreadMode::AllPosts), (0, 0));
}

/// A post whose channel the cache doesn't have yet is not stored. The
/// channel's answer is completed with it, and hearing of the post again, as
/// when its own send is answered after its event, counts it no second time.
#[tokio::test]
async fn a_post_from_before_its_channel_counts_once() {
    let new = || posted(post("p", "new", "", "u2", 20), &[]);
    let channel = event(WsEvent::ChannelUpdated(Box::new(Channel {
        id: "new".into(),
        team_id: "t1".into(),
        kind: "O".into(),
        total_msg_count: 4,
        last_post_at: 10,
        ..Channel::default()
    })));
    let (_, store, _d) = run(vec![new(), channel, new()]).await;
    let channel = sidebar::channel(store.conn(), "new").unwrap().unwrap();
    assert_eq!(channel.total_msg_count, 5);
}
